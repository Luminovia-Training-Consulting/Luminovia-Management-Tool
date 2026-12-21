/** Shared database response contracts for the accounting UI and OpenAPI. */
import { financeCurrencies as currencyCodes } from './finance'
import { z } from 'zod'

export const accountingDecimal = z.string().regex(/^(0|[1-9]\d{0,9})\.\d{2}$/)
const instant = z.string().datetime({ offset: true })
const uuid = z.string().uuid()
export const accountingCurrency = z.enum(currencyCodes)
export const accountingSourceSchema = z.enum(['own', 'lecturer_all', 'customer'])
/** Company requests require live company membership. Their saved wire format
 * uses the existing customer source and the customer-safe projection. */
export const accountingRequestSourceSchema = z.enum([...accountingSourceSchema.options, 'company'])
export type AccountingRequestSource = z.infer<typeof accountingRequestSourceSchema>
/** Integer cents preserve exact original-currency values; no FX or VAT inference. */
export function accountingCents(value: string) {
  accountingDecimal.parse(value)
  return BigInt(value.replace('.', ''))
}
/** Format integer cents without introducing floating-point rounding. */
export function accountingAmount(cents: bigint) {
  if (cents < 0n) throw new Error('invalid_amount')
  return `${cents / 100n}.${String(cents % 100n).padStart(2, '0')}`
}
const paymentSchema = z.object({
  id: uuid,
  amount: accountingDecimal,
  currency: accountingCurrency,
  paid_at: instant,
  reference: z.string(),
  voided_at: instant.nullable(),
  void_reason: z.string().nullable(),
  reverses_id: uuid.nullable(),
})
/** Both invoice sources share this export shape. Customer projections omit
 * private claim/charge details unless current gross-finance access permits them. */
export const accountingInvoiceSchema = z
  .object({
    id: uuid,
    kind: z.enum(['lecturer_invoice', 'customer_invoice']),
    number: z.string().min(1).max(80),
    issued_on: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
    due_on: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
    currency: accountingCurrency,
    recorded_total: accountingDecimal,
    paid_total: accountingDecimal,
    outstanding_total: accountingDecimal,
    status: z.enum([
      'submitted',
      'approved',
      'paid',
      'rejected',
      'cancelled',
      'registered',
      'partially_paid',
    ]),
    document_id: uuid,
    document_version_id: uuid,
    document_sha256: z.string().regex(/^[a-f0-9]{64}$/),
    organisation_id: uuid.nullable(),
    organisation_name: z.string().nullable(),
    accepted_charge_total: accountingDecimal.nullable(),
    difference_reason: z.string().nullable(),
    assignments: z.array(
      z.object({
        claim_id: uuid.nullable(),
        job_id: uuid,
        title: z.string(),
        customer_name: z.string(),
        active_invoice_item: z.boolean(),
      }),
    ),
    payments: z.array(paymentSchema),
    tax: z.object({
      status: z.literal('not_recorded'),
      net: z.null(),
      gross: z.null(),
      vat_amount: z.null(),
      vat_rate: z.null(),
    }),
    credit_note_reference: z.null(),
  })
  .superRefine((record, context) => {
    const total = accountingCents(record.recorded_total),
      paid = accountingCents(record.paid_total),
      outstanding = accountingCents(record.outstanding_total)
    const sum = record.payments.reduce(
      (result, p) =>
        result + (p.voided_at ? 0n : p.reverses_id ? -accountingCents(p.amount) : accountingCents(p.amount)),
      0n,
    )
    if (
      paid + outstanding !== total ||
      sum !== paid ||
      paid > total ||
      // Reviewed lecturer settlements can retain a contractual deadline
      // that passed before the invoice itself was issued.
      (record.kind === 'customer_invoice' && record.due_on < record.issued_on) ||
      record.payments.some((p) => p.currency !== record.currency)
    )
      context.addIssue({
        code: 'custom',
        message: 'Inconsistent original-currency invoice/payment totals',
      })
  })
export const accountingPageSchema = z.object({
  items: z.array(accountingInvoiceSchema.safeExtend({ created_at: instant })),
  has_more: z.boolean(),
})
/** Durable server snapshot for the Portal CSV and JSON exports. */
export const accountingExportSchema = z.object({
  schema_version: z.literal('luminovia.accounting/1'),
  id: uuid,
  source: accountingSourceSchema,
  created_at: instant,
  sha256: z.string().regex(/^[a-f0-9]{64}$/),
  invoices: z.array(accountingInvoiceSchema).min(1).max(100),
})
export const accountingAccessSchema = z.object({
  can_export_all_lecturers: z.boolean(),
  can_manage_customer_invoices: z.boolean(),
  can_export_customer: z.boolean(),
  can_review_company_invoice_intakes: z.boolean().optional(),
})
export type AccountingExport = z.infer<typeof accountingExportSchema>
export type LedgerRow = z.infer<typeof accountingPageSchema>['items'][number]
export const intakeStatuses = ['pending', 'approved', 'rejected'] as const
export type IntakeStatus = (typeof intakeStatuses)[number]

export const intakeAgreementSchema = z.object({
  claim_id: z.uuid(),
  job_id: z.uuid(),
  title: z.string(),
  currency: accountingCurrency,
  accepted_charge: accountingDecimal,
})
export type IntakeAgreement = z.infer<typeof intakeAgreementSchema>

export const intakeRowSchema = z.strictObject({
  id: z.uuid(),
  organisation_id: z.uuid(),
  organisation_name: z.string(),
  number: z.string(),
  issued_on: z.iso.date(),
  due_on: z.iso.date(),
  currency: accountingCurrency,
  total_amount: accountingDecimal,
  accepted_amount: accountingDecimal,
  difference_reason: z.string().nullable(),
  review_reason: z.string().nullable(),
  document_id: z.uuid().nullable(),
  document_version_id: z.uuid().nullable(),
  pdf_name: z.string().nullable(),
  status: z.enum(intakeStatuses),
  version: z.number().int().positive(),
  submitted_at: z.iso.datetime({ offset: true }),
  reviewed_at: z.iso.datetime({ offset: true }).nullable(),
  invoice_id: z.uuid().nullable(),
  agreements: z.array(intakeAgreementSchema.omit({ currency: true })).max(50),
})
export type IntakeRow = z.infer<typeof intakeRowSchema>

const intakeCursorSchema = z.strictObject({
  submitted_at: z.iso.datetime({ offset: true }),
  id: z.uuid(),
})
export type IntakeCursor = z.infer<typeof intakeCursorSchema>
export const intakePageSchema = z.strictObject({
  items: z.array(intakeRowSchema).max(25),
  next_cursor: intakeCursorSchema.nullable(),
})

export type IntakeDecision = 'approve' | 'reject'

const claimSchema = z.object({
  claim_id: uuid,
  job_id: uuid,
  title: z.string(),
  organisation_id: uuid,
  organisation_name: z.string(),
  currency: accountingCurrency,
  accepted_charge: accountingDecimal,
})
export type AccountingInvoice = z.infer<typeof accountingInvoiceSchema>

export type AccountingSource = AccountingExport['source']
export const accountingClaimsSchema = z.array(claimSchema)
export type AccountingClaim = z.infer<typeof claimSchema>
/** A page carries the server's acceptance timestamp for an exact next cursor. */
export const accountingClaimPageSchema = z.object({
  items: z.array(claimSchema.extend({ accepted_at: instant })).max(80),
  has_more: z.boolean(),
})
export const accountingReceiptSchema = z.object({ id: uuid })

const issueDate = z.string().regex(/^\d{4}-\d{2}-\d{2}$/)
export const customerCreditNoteInputSchema = z.strictObject({
  reference: z.string().trim().min(1).max(80),
  issued_on: issueDate,
  currency: accountingCurrency,
  amount: accountingDecimal.refine((value) => value !== '0.00'),
  reason: z.string().trim().min(5).max(1000),
  document_version_id: uuid,
  issued_and_reviewed: z.literal(true),
})
const customerCreditNoteSchema = customerCreditNoteInputSchema.omit({ issued_and_reviewed: true }).extend({
  id: uuid,
  invoice_id: uuid,
  document_id: uuid,
  document_sha256: z.string().regex(/^[a-f0-9]{64}$/),
  created_at: instant,
})
export const customerCreditNotePageSchema = z.object({
  items: z.array(customerCreditNoteSchema),
  has_more: z.boolean(),
})
export type CustomerCreditNote = z.infer<typeof customerCreditNoteSchema>

const creditApplicationSchema = z.object({
  id: uuid,
  credit_note_id: uuid,
  reference: z.string(),
  amount: accountingDecimal,
  reverses_id: uuid.nullable(),
  reason: z.string(),
  created_at: instant,
})
const customerRefundSchema = z.object({
  id: uuid,
  amount: accountingDecimal,
  reference: z.string(),
  reverses_id: uuid.nullable(),
  refunded_at: instant.nullable(),
  created_at: instant,
})
export const customerSettlementSchema = z
  .object({
    invoice_id: uuid,
    invoice_number: z.string().min(1).max(80).optional(),
    invoice_pdf: z.object({ document_id: uuid, document_version_id: uuid }).optional(),
    currency: accountingCurrency,
    can_manage: z.boolean(),
    original_total: accountingDecimal,
    credit_total: accountingDecimal,
    net_total: accountingDecimal,
    received_total: accountingDecimal,
    refunded_total: accountingDecimal,
    retained_total: accountingDecimal,
    outstanding_total: accountingDecimal,
    refund_due_total: accountingDecimal,
    status: z.enum(['open', 'partially_paid', 'settled', 'fully_credited', 'refund_due', 'refunded']),
    credit_applications: z.array(creditApplicationSchema).nullable(),
    refunds: z.array(customerRefundSchema).nullable(),
    // Older servers omit this addition. A company response always omits it.
    payments: z.array(paymentSchema).optional(),
  })
  .superRefine((value, context) => {
    if (
      [
        value.original_total,
        value.credit_total,
        value.net_total,
        value.received_total,
        value.refunded_total,
        value.retained_total,
        value.outstanding_total,
        value.refund_due_total,
      ].some((amount) => !accountingDecimal.safeParse(amount).success)
    )
      return
    const original = accountingCents(value.original_total),
      net = accountingCents(value.net_total),
      received = accountingCents(value.received_total),
      retained = accountingCents(value.retained_total),
      outstanding = net > retained ? net - retained : 0n,
      refundable = retained > net ? retained - net : 0n
    if (
      original - accountingCents(value.credit_total) !== net ||
      received > original ||
      received - accountingCents(value.refunded_total) !== retained ||
      accountingCents(value.outstanding_total) !== outstanding ||
      accountingCents(value.refund_due_total) !== refundable ||
      (value.credit_applications !== null) !== value.can_manage ||
      (value.refunds !== null) !== value.can_manage ||
      (!value.can_manage &&
        (value.payments !== undefined ||
          value.invoice_number !== undefined ||
          value.invoice_pdf !== undefined))
    ) {
      context.addIssue({
        code: 'custom',
        message: 'Inconsistent customer settlement balances or disclosure',
      })
    }
  })
export type CustomerSettlement = z.infer<typeof customerSettlementSchema>

export type SettlementInvoice = Pick<
  LedgerRow,
  'kind' | 'id' | 'number' | 'currency' | 'recorded_total' | 'organisation_name' | 'payments'
>
