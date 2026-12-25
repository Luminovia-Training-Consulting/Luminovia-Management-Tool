import { z } from 'zod'
import type { FinanceRequest } from './finance-routes'
import {
  accountingAccessSchema,
  accountingCents,
  accountingClaimPageSchema,
  accountingDecimal,
  accountingReceiptSchema,
  customerSettlementSchema,
  customerCreditNoteInputSchema,
  customerCreditNotePageSchema,
  type SettlementInvoice,
  type CustomerSettlement,
  type CustomerCreditNote,
  type AccountingClaim,
} from './finance-ledger-schema'
export async function assertCustomerManager(request: FinanceRequest) {
  const access = accountingAccessSchema.parse(await request('accounting_access'))
  if (!access.can_manage_customer_invoices) throw Object.assign(new Error('not_manager'), { status: 403 })
}
export async function settlement(request: FinanceRequest, row: SettlementInvoice, company: boolean) {
  if (row.kind !== 'customer_invoice') throw new Error('not_customer_invoice')
  const data = customerSettlementSchema.parse(
    await request(company ? 'accounting_company_settlement' : 'accounting_customer_settlement', {
      p_invoice_id: row.id,
    }),
  )
  if (
    data.invoice_id !== row.id ||
    data.currency !== row.currency ||
    data.original_total !== row.recorded_total ||
    (company && data.can_manage)
  )
    throw new Error('settlement_scope')
  return data
}
export async function linkedSettlement(request: FinanceRequest, id: unknown) {
  const key = z.uuid().parse(id).toLowerCase()
  const data = customerSettlementSchema.parse(
    await request('accounting_customer_settlement', { p_invoice_id: key }),
  )
  if (!data.can_manage || data.invoice_id !== key)
    throw Object.assign(new Error('invalid_linked_invoice'), { status: 403 })
  const invoice: SettlementInvoice = {
    kind: 'customer_invoice',
    id: key,
    number: data.invoice_number ?? key,
    currency: data.currency,
    recorded_total: data.original_total,
    organisation_name: null,
    payments: data.payments ?? [],
  }
  return { invoice, data }
}
export async function creditNotes(
  request: FinanceRequest,
  row: SettlementInvoice,
  before?: CustomerCreditNote,
) {
  const page = customerCreditNotePageSchema.parse(
    await request('accounting_customer_credit_notes', {
      p_invoice_id: row.id,
      p_before_id: before?.id ?? null,
      p_before_at: before?.created_at ?? null,
      p_limit: 40,
    }),
  )
  if (
    (page.has_more && !page.items.length) ||
    page.items.some(
      (note) => note.invoice_id !== row.id || note.currency !== row.currency || note.id === before?.id,
    )
  )
    throw new Error('credit_scope')
  return page
}
export async function claimCandidates(
  request: FinanceRequest,
  search: string,
  before?: { accepted_at: string; claim_id: string },
) {
  const page = accountingClaimPageSchema.parse(
    await request('accounting_customer_claims_page', {
      p_search: search.trim(),
      p_before_at: before?.accepted_at ?? null,
      p_before_id: before?.claim_id ?? null,
      p_limit: 40,
    }),
  )
  if ((page.has_more && !page.items.length) || page.items.some((item) => item.claim_id === before?.claim_id))
    throw new Error('invalid_claim_page')
  return page
}
export function active<T extends { id: string; reverses_id: string | null }>(entries: T[]) {
  const reversed = new Set(entries.map((entry) => entry.reverses_id))
  return entries.filter(
    (item) => !item.reverses_id && !reversed.has(item.id) && !('voided_at' in item && item.voided_at),
  )
}
export type JournalAction = 'payment' | 'refund' | 'apply' | 'unapply' | 'reversePayment' | 'reverseRefund'
export type JournalInput = {
  action: JournalAction
  amount: string
  at: string
  reference: string
  target: string
}
export function journalChoices(
  row: SettlementInvoice,
  data: CustomerSettlement,
  notes: CustomerCreditNote[],
) {
  const applications = active(data.credit_applications ?? [])
  const applied = new Set(applications.map((entry) => entry.credit_note_id))
  return {
    apply: notes.filter(
      (note) => !applied.has(note.id) && note.invoice_id === row.id && note.currency === row.currency,
    ),
    unapply: applications,
    reversePayment: active(data.payments ?? row.payments),
    reverseRefund: active(data.refunds ?? []),
    payment: [],
    refund: [],
  }
}
export function journalCommand(
  row: SettlementInvoice,
  data: CustomerSettlement,
  notes: CustomerCreditNote[],
  input: JournalInput,
) {
  if (!data.can_manage || row.id !== data.invoice_id || row.currency !== data.currency) return null
  const { action, target } = input,
    reference = input.reference.trim()
  const common = { p_invoice_id: row.id }
  if (action === 'payment' || action === 'refund') {
    const refund = action === 'refund'
    const decimal = accountingDecimal.safeParse(input.amount.trim().replace(',', '.')).data
    const remainingGross = accountingCents(data.original_total) - accountingCents(data.received_total)
    const outstanding = accountingCents(data.outstanding_total)
    const limit = refund
      ? accountingCents(data.refund_due_total)
      : outstanding < remainingGross
        ? outstanding
        : remainingGross
    const rawAt = input.at.trim()
    const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?$/.exec(rawAt)
    const instant = z.iso.datetime({ local: true }).safeParse(rawAt)
    if (
      !reference ||
      reference.length > (refund ? 120 : 1000) ||
      !decimal ||
      accountingCents(decimal) <= 0n ||
      accountingCents(decimal) > limit ||
      !instant.success ||
      !match
    )
      return null
    const year = Number(match[1])
    const month = Number(match[2])
    const day = Number(match[3])
    const hour = Number(match[4])
    const minute = Number(match[5])
    const second = Number(match[6] ?? '0')
    const at = new Date(0)
    at.setUTCFullYear(year, month - 1, day)
    at.setUTCHours(hour, minute, second, 0)
    if (
      !Number.isFinite(at.getTime()) ||
      at.getUTCFullYear() !== year ||
      at.getUTCMonth() !== month - 1 ||
      at.getUTCDate() !== day ||
      at.getUTCHours() !== hour ||
      at.getUTCMinutes() !== minute ||
      at.getUTCSeconds() !== second ||
      at.getTime() > Date.now()
    )
      return null
    return {
      name: refund ? 'record_customer_invoice_refund' : 'record_customer_invoice_payment',
      payload: {
        ...common,
        p_amount: decimal,
        p_reference: reference,
        [refund ? 'p_refunded_at' : 'p_paid_at']: at.toISOString(),
      },
    }
  }
  if (
    reference.length < 5 ||
    reference.length > 1000 ||
    !journalChoices(row, data, notes)[action].some((entry) => entry.id === target)
  )
    return null
  const map = {
    apply: ['apply_customer_invoice_credit_note', 'p_credit_note_id'],
    unapply: ['reverse_customer_invoice_credit_note', 'p_application_id'],
    reversePayment: ['reverse_customer_invoice_payment', 'p_payment_id'],
    reverseRefund: ['reverse_customer_invoice_refund', 'p_refund_id'],
  } as const
  const [name, field] = map[action]
  return { name, payload: { ...common, p_reason: reference, [field]: target } }
}

export function registerCommand(
  fields: { number: string; issued: string; due: string; amount: string; reason: string },
  version: string,
  claims: AccountingClaim[],
  invoice?: SettlementInvoice,
) {
  const total = accountingDecimal.safeParse(fields.amount.trim().replace(',', '.')).data
  const number = fields.number.trim(),
    reason = fields.reason.trim()
  if (
    !total ||
    accountingCents(total) === 0n ||
    !z.uuid().safeParse(version).success ||
    !number ||
    number.length > 80 ||
    reason.length > 1000 ||
    !z.iso.date().safeParse(fields.issued).success
  )
    return null
  if (invoice) {
    const proposal = customerCreditNoteInputSchema.safeParse({
      reference: number,
      issued_on: fields.issued,
      currency: invoice.currency,
      amount: total,
      reason,
      document_version_id: version,
      issued_and_reviewed: true,
    })
    if (invoice.kind !== 'customer_invoice' || !proposal.success) return null
    return {
      name: 'register_customer_credit_note',
      payload: { p_invoice_id: invoice.id, p_payload: proposal.data },
    }
  }
  const first = claims[0]
  if (
    !first ||
    claims.length > 50 ||
    new Set(claims.map((item) => item.claim_id)).size !== claims.length ||
    claims.some(
      (item) => item.organisation_id !== first.organisation_id || item.currency !== first.currency,
    ) ||
    !z.iso.date().safeParse(fields.due).success ||
    fields.due < fields.issued
  )
    return null
  const sum = claims.reduce((n, item) => n + accountingCents(item.accepted_charge), 0n)
  if (sum !== accountingCents(total) && reason.length < 5) return null
  return {
    name: 'register_customer_invoice',
    payload: {
      p_payload: {
        claim_ids: claims.map((item) => item.claim_id).sort(),
        number,
        issued_on: fields.issued,
        due_on: fields.due,
        currency: first.currency,
        total_amount: total,
        document_version_id: version,
        difference_reason: reason,
      },
    },
  }
}
export async function writeCustomer(
  request: FinanceRequest,
  command: NonNullable<ReturnType<typeof registerCommand> | ReturnType<typeof journalCommand>>,
  key: string,
) {
  await assertCustomerManager(request)
  return accountingReceiptSchema.parse(
    await request(command.name, { ...command.payload, p_request_id: z.uuid().parse(key) }),
  )
}
