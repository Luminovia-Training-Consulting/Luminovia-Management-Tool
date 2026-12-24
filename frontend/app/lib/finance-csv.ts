import { saveBlob } from './document-download'
import { accountingExportSchema, type AccountingExport } from './finance-ledger-schema'

import { csvText } from '../../shared/finance/csv'
export { csvCell, csvText } from '../../shared/finance/csv'

/** Stable machine headers and the shared formula-safe encoder preserve exact
 * monetary strings while neutralizing authored spreadsheet expressions. */
export function accountingCsv(snapshot: AccountingExport) {
  const validated = accountingExportSchema.parse(snapshot)
  return csvText([
    [
      'schema_version',
      'export_id',
      'as_of',
      'source',
      'invoice_id',
      'kind',
      'invoice_number',
      'issued_on',
      'due_on',
      'currency',
      'recorded_total',
      'paid_total',
      'outstanding_total',
      'status',
      'organisation_id',
      'organisation_name',
      'assignment_ids',
      'job_ids',
      'payment_references',
      'tax_status',
      'tax_net',
      'tax_gross',
      'vat_amount',
      'vat_rate',
      'document_sha256',
    ],
    ...validated.invoices.map((i) => [
      validated.schema_version,
      validated.id,
      validated.created_at,
      validated.source,
      i.id,
      i.kind,
      i.number,
      i.issued_on,
      i.due_on,
      i.currency,
      i.recorded_total,
      i.paid_total,
      i.outstanding_total,
      i.status,
      i.organisation_id,
      i.organisation_name,
      i.assignments
        .map((a) => a.claim_id ?? '')
        .filter(Boolean)
        .join(';'),
      i.assignments.map((a) => a.job_id).join(';'),
      i.payments.map((p) => p.reference).join(';'),
      i.tax.status,
      '',
      '',
      '',
      '',
      i.document_sha256,
    ]),
  ])
}
/** Deliver only a validated server response and promptly release its Blob URL. */
export function downloadAccounting(snapshot: AccountingExport, format: 'json' | 'csv') {
  const validated = accountingExportSchema.parse(snapshot)
  const text = format === 'json' ? JSON.stringify(validated, null, 2) : accountingCsv(validated)
  saveBlob(
    new Blob([text], {
      type: format === 'json' ? 'application/json' : 'text/csv;charset=utf-8',
    }),
    `luminovia-accounting-${validated.id}.${format}`,
  )
}

export interface DatevEntry {
  amount: string | number
  debitCredit?: 'S' | 'H'
  currency?: string
  documentDate: string
  reference?: string
  bookingText: string
  account?: string
  contraAccount?: string
}

export interface DatevMeta {
  consultantNumber?: string
  clientNumber?: string
  fiscalYearStart?: string
  periodStart?: string
  periodEnd?: string
  description?: string
}

function datevAmount(value: string | number): string {
  const num = typeof value === 'number' ? value : Number(String(value).replace(',', '.'))
  if (!Number.isFinite(num)) return '0,00'
  return Math.abs(num).toFixed(2).replace('.', ',')
}

function datevDayMonth(isoDate: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(isoDate.trim())
  return m ? `${m[3]}${m[2]}` : ''
}

function datevCompactDate(isoDate: string | undefined): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec((isoDate ?? '').trim())
  return m ? `${m[1]}${m[2]}${m[3]}` : ''
}

function datevCell(value: string | number | undefined): string {
  const text = String(value ?? '').replace(/[\r\n]+/g, ' ')
  const safe = /^[=+\-@\t\r]/.test(text) ? `'${text}` : text
  if (/[;"\n\r]/.test(safe)) return `"${safe.replace(/"/g, '""')}"`
  return safe
}

/** Build a DATEV Buchungsstapel EXTF CSV (UTF-8 BOM, `;` delimiter, German decimal comma). */
export function datevCsv(rows: readonly DatevEntry[], meta: DatevMeta = {}): string {
  const now = new Date()
  const stamp = `${now.getUTCFullYear()}${String(now.getUTCMonth() + 1).padStart(2, '0')}${String(now.getUTCDate()).padStart(2, '0')}000000000`
  const fyStart = datevCompactDate(meta.fiscalYearStart) || `${now.getUTCFullYear()}0101`
  const pStart = datevCompactDate(meta.periodStart) || fyStart
  const pEnd = datevCompactDate(meta.periodEnd) || `${now.getUTCFullYear()}1231`
  const headerMeta = [
    'EXTF',
    700,
    21,
    'Buchungsstapel',
    12,
    stamp,
    '',
    'RE',
    '',
    '',
    meta.consultantNumber ?? '',
    meta.clientNumber ?? '',
    fyStart,
    4,
    pStart,
    pEnd,
    meta.description ?? 'Luminovia Export',
    '',
    1,
    0,
    0,
    'EUR',
  ]
  const columns = [
    'Umsatz (ohne Soll/Haben-Kz)',
    'Soll/Haben-Kennzeichen',
    'WKZ Umsatz',
    'Kurs',
    'Basis-Umsatz',
    'WKZ Basis-Umsatz',
    'Konto',
    'Gegenkonto (ohne BU-Schlüssel)',
    'BU-Schlüssel',
    'Belegdatum',
    'Belegfeld 1',
    'Belegfeld 2',
    'Skonto',
    'Buchungstext',
  ]
  const lines = [
    headerMeta.map(datevCell).join(';'),
    columns.map(datevCell).join(';'),
    ...rows.map((row) =>
      [
        datevAmount(row.amount),
        row.debitCredit ?? 'S',
        (row.currency || 'EUR').toUpperCase(),
        '',
        '',
        '',
        row.account ?? '8400',
        row.contraAccount ?? '10000',
        '',
        datevDayMonth(row.documentDate),
        (row.reference ?? '').slice(0, 36),
        '',
        '',
        row.bookingText.slice(0, 60),
      ]
        .map(datevCell)
        .join(';'),
    ),
  ]
  return `\uFEFF${lines.join('\r\n')}\r\n`
}

export function downloadDatevCsv(filename: string, rows: readonly DatevEntry[], meta: DatevMeta = {}) {
  const safeName = filename.endsWith('.csv') ? filename : `${filename}.csv`
  saveBlob(new Blob([datevCsv(rows, meta)], { type: 'text/csv;charset=utf-8' }), safeName)
}
