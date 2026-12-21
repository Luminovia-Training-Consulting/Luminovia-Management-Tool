import { calculateInvoiceSettlement, type SettlementUnit } from '../../shared/finance/invoice-settlement'
import { pairs } from '../../shared/finance/settlement-text'
import { money, type financeCurrencies } from './finance'
export type WorksheetSummary = { text: string; cents: number }
export function emptyUnit(): SettlementUnit {
  return {
    kind: 'teaching',
    day: '',
    assessmentReference: '',
    reason: '',
    agreedFee: '',
    credited: '0',
    scheduled: '',
    receivedNotice: '',
    originalCustomerFee: '',
    receivedCustomerCompensation: '',
  }
}
// Only derived lecturer totals may leave the worksheet. Never include receipts or customer rates.
export function calculateSummary(
  units: SettlementUnit[],
  zone: string,
  currency: (typeof financeCurrencies)[number],
) {
  const totals = calculateInvoiceSettlement(units, zone.trim())
  if (!totals.ok)
    return {
      error: totals.row
        ? pairs.rowIssue[0]
            .replace('{{count}}', String(totals.row))
            .replace('{{issue}}', pairs[totals.error][0])
        : pairs[totals.error][0],
    }
  const rows: [string, number][] = [
    [pairs.deliveredTotal[0], totals.deliveredCents],
    [pairs.cancellationTotal[0], totals.cancellationCents],
  ]
  if (units.some((u) => u.kind === 'nonTeaching'))
    rows.push([pairs.nonTeachingTotal[0], totals.nonTeachingCents])
  rows.push([pairs.creditTotal[0], totals.creditedCents], [pairs.openTotal[0], totals.openCents])
  return {
    summary: {
      text: rows.map(([label, value]) => label + ': ' + money(value / 100, currency)).join('\n'),
      cents: totals.openCents,
    },
  }
}
