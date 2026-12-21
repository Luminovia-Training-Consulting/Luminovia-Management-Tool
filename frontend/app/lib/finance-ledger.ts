import { z } from 'zod'
import type { FinanceScope, FinanceRequest } from './finance-routes'
import {
  accountingAccessSchema,
  accountingPageSchema,
  accountingExportSchema,
  intakeRowSchema,
  type AccountingRequestSource,
  type AccountingExport,
  type IntakeRow,
  type IntakeDecision,
} from './finance-ledger-schema'

export function ledgerSources(scope: FinanceScope, data: unknown) {
  const access = accountingAccessSchema.parse(data)
  const sources: AccountingRequestSource[] = []
  if (scope === 'personal') sources.push('own')
  if (scope === 'company' && access.can_export_customer) sources.push('company')
  if (scope === 'staff') {
    if (access.can_export_customer) sources.push('customer')
    if (access.can_export_all_lecturers) sources.push('lecturer_all')
  }
  return sources
}
function matchInvoices(source: AccountingRequestSource, rows: AccountingExport['invoices']) {
  const kind = source === 'customer' || source === 'company' ? 'customer_invoice' : 'lecturer_invoice'
  if (
    new Set(rows.map((i) => i.id)).size !== rows.length ||
    rows.some(
      (i) =>
        i.kind !== kind ||
        (source === 'company' &&
          (i.accepted_charge_total !== null ||
            i.difference_reason !== null ||
            i.assignments.some((a) => a.claim_id !== null))),
    )
  )
    throw new Error('ledger_scope')
}
export async function ledgerPage(
  request: FinanceRequest,
  source: AccountingRequestSource,
  search: string,
  before?: { id: string; created_at: string },
) {
  const query = search.trim()
  const args = {
    p_source: source,
    p_before_at: before?.created_at ?? null,
    p_before_id: before?.id ?? null,
    p_limit: 40,
  }
  const result = accountingPageSchema.parse(
    await (query
      ? request('accounting_invoice_search', { ...args, p_search: query })
      : request('accounting_invoices', args)),
  )
  matchInvoices(source, result.items)
  if (
    result.items.length > 40 ||
    (result.has_more && !result.items.length) ||
    result.items.some((row) => row.id === before?.id)
  )
    throw new Error('ledger_page')
  return result
}
export async function ledgerExport(
  request: FinanceRequest,
  source: AccountingRequestSource,
  selected: string[],
  key: string,
) {
  const ids = z.array(z.uuid()).min(1).max(100).parse(selected).sort()
  if (new Set(ids).size !== ids.length) throw new Error('ledger_selection')
  const snapshot = accountingExportSchema.parse(
    await request('create_accounting_export', {
      p_source: source,
      p_invoice_ids: ids,
      p_request_id: z.uuid().parse(key),
    }),
  )
  matchInvoices(source, snapshot.invoices)
  if (
    snapshot.source !== (source === 'company' ? 'customer' : source) ||
    snapshot.invoices.length !== ids.length ||
    snapshot.invoices.some((i) => !ids.includes(i.id))
  )
    throw new Error('ledger_export')
  return snapshot
}
export function intakeDecisionAllowed(
  row: IntakeRow,
  action: IntakeDecision,
  reason: string,
  confirmed: boolean,
) {
  if (row.status !== 'pending' || reason.trim().length > 1000) return false
  if (action === 'approve' && (!confirmed || !row.document_version_id)) return false
  return (action === 'approve' && row.total_amount === row.accepted_amount) || reason.trim().length >= 5
}
export async function reviewIntake(
  request: FinanceRequest,
  row: IntakeRow,
  action: IntakeDecision,
  reason: string,
  confirmed: boolean,
  key: string,
) {
  if (!intakeDecisionAllowed(row, action, reason, confirmed)) throw new Error('intake_unreviewed')
  const result = intakeRowSchema.parse(
    await request('review_company_invoice_intake', {
      p_intake_id: row.id,
      p_expected_version: row.version,
      p_action: action,
      p_reason: reason.trim(),
      p_request_id: z.uuid().parse(key),
    }),
  )
  if (
    result.id !== row.id ||
    result.organisation_id !== row.organisation_id ||
    result.status !== (action === 'approve' ? 'approved' : 'rejected')
  )
    throw new Error('intake_receipt')
  return result
}
