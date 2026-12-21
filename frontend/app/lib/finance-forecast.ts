import { z } from 'zod'
import { browserForecast } from '../../shared/finance/forecast'
import { csvText } from './finance-csv'
import { saveBlob } from './document-download'
import type { FinanceRequest } from './finance-routes'

export function validForecast(from: string, until: string) {
  return (
    z.iso.date().safeParse(from).success &&
    z.iso.date().safeParse(until).success &&
    from >= '1900-01-01' &&
    until <= '2200-01-01' &&
    until > from &&
    Date.parse(until) - Date.parse(from) <= 367 * 86400000
  )
}
export async function financeForecast(
  request: FinanceRequest,
  period: { from: string; until: string },
  percentage: number,
  permissions: readonly string[],
  exporting = false,
) {
  const denied = () => Object.assign(new Error('forecast_scope'), { status: 403 })
  if (!permissions.includes('finance.manage') || (exporting && !permissions.includes('jobs.manage')))
    throw denied()
  if (
    !validForecast(period.from, period.until) ||
    !Number.isInteger(percentage) ||
    percentage < 0 ||
    percentage > 100
  )
    throw new Error('forecast_period')
  const probability = percentage / 100
  const report = browserForecast(
    await request('finance_forecast', {
      p_from: period.from,
      p_until: period.until,
      p_pipeline_probability: probability,
      ...(percentage ? {} : { p_projection: exporting ? 'browser_payments' : 'browser_confirmed' }),
    }),
  )
  if (
    report.from !== period.from ||
    report.until !== period.until ||
    report.pipeline_probability !== probability ||
    report.months.length > 56
  )
    throw new Error('forecast_mismatch')
  const current = exporting ? z.array(z.string()).parse(await request('get_my_permissions')) : permissions
  if (!current.includes('finance.manage') || (exporting && !current.includes('jobs.manage'))) throw denied()
  const gross =
    report.gross_authorized &&
    current.includes('finance.gross.read') &&
    permissions.includes('finance.gross.read')
  return {
    ...report,
    gross_authorized: gross,
    months: report.months.map((row) =>
      gross
        ? row
        : {
            ...row,
            accepted_gross_known: null,
            accepted_margin_known: null,
            unknown_gross_claims: null,
            unpriced_internal_count: null,
            pipeline_gross_known: null,
            pipeline_margin_known: null,
            pipeline_margin_unknown_positions: null,
          },
    ),
  }
}
export function exportForecast(report: Awaited<ReturnType<typeof financeForecast>>) {
  if (!navigator.onLine || !report.months.length) throw new Error('forecast_empty')
  const full = report.pipeline_probability > 0,
    gross = report.gross_authorized
  const content = csvText([
    [
      'Von',
      'Bis exklusiv',
      'Zeitzone',
      'Monat',
      'Währung',
      'Bestätigte Honorare',
      'Honorarzahlungen',
      ...(gross ? ['Auftragswert', 'Marge', 'Fehlende Auftragswerte'] : []),
      ...(full ? ['Wahrscheinlichkeit %', 'Potenzielle Honorare', 'Unbekannte Honorare'] : []),
      ...(full && gross ? ['Potenzielle Auftragswerte', 'Potenzielle Marge', 'Unbekannte Margen'] : []),
    ],
    ...report.months.map((row) => [
      report.from,
      report.until,
      report.time_zone,
      row.month,
      row.currency,
      row.accepted_lecturer_cost,
      row.lecturer_invoice_payments,
      ...(gross ? [row.accepted_gross_known, row.accepted_margin_known, row.unknown_gross_claims] : []),
      ...(full
        ? [
            Math.round(report.pipeline_probability * 100),
            row.pipeline_lecturer_cost_known,
            row.pipeline_cost_unknown_positions,
          ]
        : []),
      ...(full && gross
        ? [row.pipeline_gross_known, row.pipeline_margin_known, row.pipeline_margin_unknown_positions]
        : []),
    ]),
  ])
  saveBlob(
    new Blob([content], { type: 'text/csv;charset=utf-8' }),
    'luminovia-' + (full ? 'forecast' : 'confirmed') + '-' + report.from + '-' + report.until + '.csv',
  )
}
