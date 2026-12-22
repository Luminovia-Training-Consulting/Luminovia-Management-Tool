import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
import {
  assignmentFinanceSchema,
  assignmentFinanceExportSchema,
} from '../../shared/finance/assignment-finance-schema'
import { assignmentFinanceCsv } from '../../shared/finance/assignment-finance-csv'
import { financeEarningsExportSchema } from '../../shared/finance/earnings-schema'
import { csvText } from '../../shared/finance/csv'
import { earningStatus } from './finance-details'
export const assignmentPeriod = z
  .object({ p_from: z.iso.date(), p_through: z.iso.date() })
  .refine(
    (p) =>
      p.p_from >= '0001-01-01' &&
      p.p_through >= p.p_from &&
      Date.parse(p.p_through) - Date.parse(p.p_from) < 93 * 86400000,
  )
export type AssignmentPeriod = z.infer<typeof assignmentPeriod>
export async function reconciliation(rpc: ScopedRpc, claim: string) {
  const row = assignmentFinanceSchema.parse(
    await rpc('assignment_finance_reconciliation', { p_claim_id: z.uuid().parse(claim) }),
  )
  if (row.claim_id && row.claim_id !== claim) throw new Error('denied')
  return row
}
export const reconciliationAmounts = {
  agreed_lecturer: 'Vereinbartes Honorar',
  adjustment_lecturer: 'Anpassungen',
  agreed_customer: 'Kundenpreis',
  contract_margin: 'Vertragsmarge',
  cancellation_compensation: 'Ausfallhonorar',
  lecturer_invoiced: 'Honorar abgerechnet',
  lecturer_paid: 'Ausgezahlt',
  lecturer_outstanding: 'Honorar offen',
  customer_invoiced: 'Kundenrechnung',
  customer_net_invoiced: 'Netto abgerechnet',
  customer_received: 'Eingegangen',
  customer_retained: 'Einbehalten',
  customer_outstanding: 'Kundenforderung offen',
}
export async function assignmentFile(rpc: ScopedRpc, input: AssignmentPeriod, format: 'csv' | 'json') {
  const p = assignmentPeriod.parse(input)
  const report = assignmentFinanceExportSchema.parse(await rpc('assignment_finance_export', p))
  if (
    report.from !== p.p_from ||
    report.through !== p.p_through ||
    report.assignments.some((row) => row.finance.claim_id && row.claim_id !== row.finance.claim_id)
  )
    throw new Error('denied')
  if (!report.assignments.length) return
  const json = format === 'json'
  const text = json ? JSON.stringify(report, null, 2) : assignmentFinanceCsv(report)
  return {
    name: 'luminovia-assignment-settlement-' + report.from + '-' + report.through + '.' + format,
    blob: new Blob([text], { type: json ? 'application/json' : 'text/csv;charset=utf-8' }),
  }
}
export async function earningsFile(rpc: ScopedRpc, all: boolean) {
  const rows = financeEarningsExportSchema.parse(
    await rpc('finance_earnings_export', { p_all: all, p_claim_id: null }),
  )
  if (!rows.length) return
  const text = csvText([
    ['Auftrag', 'Lehrkraft', 'Kunde', 'Beginn', 'Gesamt', 'ISO 4217', 'Status'],
    ...rows.map((r) => [
      r.title,
      r.lecturer_name,
      r.customer_name,
      r.starts_at,
      r.total_amount,
      r.currency,
      earningStatus[r.stage],
    ]),
  ])
  return { name: 'luminovia-earnings.csv', blob: new Blob([text], { type: 'text/csv;charset=utf-8' }) }
}
