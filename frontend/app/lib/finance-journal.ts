import { accountingAccessSchema } from './finance-ledger-schema'
import {
  settlementJournalPeriodSchema,
  settlementJournalSchema,
  type SettlementJournalPeriod,
  type SettlementJournal,
} from '../../shared/finance/settlement-journal-schema'
import {
  filterSettlementJournal,
  settlementJournalCsv,
  settlementJournalTotalsCsv,
  type SettlementJournalFile,
  type SettlementJournalFilter,
} from '../../shared/finance/settlement-journal'
import type { ScopedRpc } from './scoped-rpc'
export async function readJournal(rpc: ScopedRpc, period: SettlementJournalPeriod) {
  const request = settlementJournalPeriodSchema.parse(period)
  const rights = accountingAccessSchema.parse(await rpc('accounting_access', {}))
  if (!rights.can_manage_customer_invoices && !rights.can_export_all_lecturers) throw new Error('denied')
  const report = settlementJournalSchema.parse(await rpc('accounting_settlement_with_expenses', request))
  if (
    report.from !== request.p_from ||
    report.to !== request.p_to ||
    report.scopes.some((scope) =>
      scope === 'customer' ? !rights.can_manage_customer_invoices : !rights.can_export_all_lecturers,
    )
  )
    throw new Error('denied')
  return report
}
export function journalDownload(
  report: SettlementJournal,
  filter: SettlementJournalFilter,
  file: SettlementJournalFile,
) {
  const result = filterSettlementJournal(report, filter)
  const json = file === 'json',
    totals = file === 'totals_csv'
  const content = json
    ? JSON.stringify(result, null, 2)
    : totals
      ? settlementJournalTotalsCsv(result)
      : settlementJournalCsv(result)
  const suffix = [filter.currency, filter.kind, filter.posting, totals && 'totals']
    .filter(Boolean)
    .map((key) => '-' + key)
    .join('')
  return {
    name:
      'luminovia-settlement-journal-' + report.from + '-' + report.to + suffix + (json ? '.json' : '.csv'),
    blob: new Blob([content], { type: json ? 'application/json' : 'text/csv;charset=utf-8' }),
  }
}
