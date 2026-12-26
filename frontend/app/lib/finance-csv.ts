import { saveBlob } from './document-download'
import { accountMapping, type ChartOfAccounts, type TaxRule } from './finance-engine'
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
  exchangeRate?: string
  baseAmount?: string | number
  baseCurrency?: string
  documentDate: string
  reference?: string
  bookingText: string
  account?: string
  contraAccount?: string
  taxRule?: TaxRule
  bookingCategory?: 'revenue' | 'expense'
  buKey?: string
}

export interface DatevMeta {
  consultantNumber?: string
  clientNumber?: string
  fiscalYearStart?: string
  periodStart?: string
  periodEnd?: string
  description?: string
  currency?: string
  chartOfAccounts?: ChartOfAccounts
}

/**
 * Standard SKR03 accounts used across Luminovia DATEV exports:
 * - 10000: Debitor (Sammel-/Personenkonto)
 * - 70000: Kreditor (Sammel-/Personenkonto)
 * - 1200: Bank
 * - 8400: Erlöse 19% USt (never used for payouts/refunds)
 * - 8736: Erlösschmälerungen 19% USt (customer credit notes)
 * - 3100: Fremdleistungen (incoming lecturer/subcontractor invoices)
 * - 4660 / 4664 / 4666: Reisekosten (Fahrt / Verpflegung / Übernachtung)
 * - 4980 / 4900: Betriebsbedarf / sonstige betriebliche Aufwendungen
 */
const DATEV_EXTF_COLUMNS: readonly string[] = [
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
  'Postensperre',
  'Diverse Adressnummer',
  'Geschäftspartnerbank',
  'Sachverhalt',
  'Zinssperre',
  'Beleglink',
  'Beleginfo - Art 1',
  'Beleginfo - Inhalt 1',
  'Beleginfo - Art 2',
  'Beleginfo - Inhalt 2',
  'Beleginfo - Art 3',
  'Beleginfo - Inhalt 3',
  'Beleginfo - Art 4',
  'Beleginfo - Inhalt 4',
  'Beleginfo - Art 5',
  'Beleginfo - Inhalt 5',
  'Beleginfo - Art 6',
  'Beleginfo - Inhalt 6',
  'Beleginfo - Art 7',
  'Beleginfo - Inhalt 7',
  'Beleginfo - Art 8',
  'Beleginfo - Inhalt 8',
  'KOST1 - Kostenstelle',
  'KOST2 - Kostenstelle',
  'Kost-Menge',
  'EU-Land u. UStID (Bestimmung)',
  'EU-Steuersatz (Bestimmung)',
  'Abw. Versteuerungsart',
  'Sachverhalt L+L',
  'Funktionsergänzung L+L',
  'BU 49 Hauptfunktionstyp',
  'BU 49 Hauptfunktionsnummer',
  'BU 49 Funktionsergänzung',
  'Zusatzinformation - Art 1',
  'Zusatzinformation- Inhalt 1',
  'Zusatzinformation - Art 2',
  'Zusatzinformation- Inhalt 2',
  'Zusatzinformation - Art 3',
  'Zusatzinformation- Inhalt 3',
  'Zusatzinformation - Art 4',
  'Zusatzinformation- Inhalt 4',
  'Zusatzinformation - Art 5',
  'Zusatzinformation- Inhalt 5',
  'Zusatzinformation - Art 6',
  'Zusatzinformation- Inhalt 6',
  'Zusatzinformation - Art 7',
  'Zusatzinformation- Inhalt 7',
  'Zusatzinformation - Art 8',
  'Zusatzinformation- Inhalt 8',
  'Zusatzinformation - Art 9',
  'Zusatzinformation- Inhalt 9',
  'Zusatzinformation - Art 10',
  'Zusatzinformation- Inhalt 10',
  'Zusatzinformation - Art 11',
  'Zusatzinformation- Inhalt 11',
  'Zusatzinformation - Art 12',
  'Zusatzinformation- Inhalt 12',
  'Zusatzinformation - Art 13',
  'Zusatzinformation- Inhalt 13',
  'Zusatzinformation - Art 14',
  'Zusatzinformation- Inhalt 14',
  'Zusatzinformation - Art 15',
  'Zusatzinformation- Inhalt 15',
  'Zusatzinformation - Art 16',
  'Zusatzinformation- Inhalt 16',
  'Zusatzinformation - Art 17',
  'Zusatzinformation- Inhalt 17',
  'Zusatzinformation - Art 18',
  'Zusatzinformation- Inhalt 18',
  'Zusatzinformation - Art 19',
  'Zusatzinformation- Inhalt 19',
  'Zusatzinformation - Art 20',
  'Zusatzinformation- Inhalt 20',
  'Stück',
  'Gewicht',
  'Zahlweise',
  'Forderungsart',
  'Veranlagungsjahr',
  'Zugeordnete Fälligkeit',
  'Skontotyp',
  'Auftragsnummer',
  'Buchungstyp',
  'USt-Schlüssel (Anzahlungen)',
  'EU-Land (Anzahlungen)',
  'Sachverhalt L+L (Anzahlungen)',
  'EU-Steuersatz (Anzahlungen)',
  'Erlöskonto (Anzahlungen)',
  'Herkunft-Kz',
  'Buchungs GUID',
  'KOST-Datum',
  'SEPA-Mandatsreferenz',
  'Skontosperre',
  'Gesellschaftername',
  'Beteiligtennummer',
  'Identifikationsnummer',
  'Zeichnernummer',
  'Postensperre bis',
  'Bezeichnung SoBil-Sachverhalt',
  'Kennzeichen SoBil-Buchung',
  'Festschreibung',
  'Leistungsdatum',
  'Datum Zuord. Steuerperiode',
  'Fälligkeit',
  'Generalumkehr (GU)',
  'Steuersatz',
  'Land',
  'Abrechnungsreferenz',
  'BVV-Position',
  'EU-Land u. UStID (Ursprung)',
  'EU-Steuersatz (Ursprung)',
  'Abw. Skontokonto',
]

function parseDatevNumber(value: string | number): number {
  if (typeof value === 'number') return Number.isFinite(value) ? value : 0
  const trimmed = value.trim().replace(/\s+/g, '')
  if (!trimmed) return 0
  const lastComma = trimmed.lastIndexOf(',')
  const lastDot = trimmed.lastIndexOf('.')
  let normalized = trimmed
  if (lastComma !== -1 && lastDot !== -1) {
    normalized =
      lastComma > lastDot ? trimmed.replace(/\./g, '').replace(',', '.') : trimmed.replace(/,/g, '')
  } else if (lastComma !== -1) {
    normalized = trimmed.replace(',', '.')
  }
  const num = Number(normalized)
  return Number.isFinite(num) ? num : 0
}

function datevAmount(num: number): string {
  if (!Number.isFinite(num)) return '0,00'
  return Math.abs(num).toFixed(2).replace('.', ',')
}

function datevDebitCredit(explicit: 'S' | 'H' | undefined, parsedAmount: number): 'S' | 'H' {
  if (explicit === 'H') return 'H'
  if (parsedAmount < 0) return 'H'
  return explicit ?? 'S'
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

function resolveBatchCurrency(rows: readonly DatevEntry[], explicit?: string): string {
  const trimmed = explicit?.trim().toUpperCase()
  if (trimmed) return trimmed
  const unique = new Set<string>()
  for (const row of rows) {
    const code = row.currency?.trim().toUpperCase()
    if (code) unique.add(code)
  }
  return unique.size === 1 ? [...unique][0]! : ''
}

function resolvePeriodBounds(rows: readonly DatevEntry[], meta: DatevMeta, fallbackYear: number) {
  const rowDates = rows
    .map((row) => datevCompactDate(row.documentDate))
    .filter(Boolean)
    .sort()
  const earliestRow = rowDates[0]
  const latestRow = rowDates.at(-1)
  let pStart = datevCompactDate(meta.periodStart) || earliestRow || `${fallbackYear}0101`
  let pEnd = datevCompactDate(meta.periodEnd) || latestRow || `${pStart.slice(0, 4)}1231`
  if (pEnd < pStart) {
    const tmp = pStart
    pStart = pEnd
    pEnd = tmp
  }
  let fyStart = datevCompactDate(meta.fiscalYearStart) || `${pStart.slice(0, 4)}0101`
  if (!meta.fiscalYearStart && fyStart > pStart) {
    fyStart = `${pStart.slice(0, 4)}0101`
  }
  return { fyStart, pStart, pEnd }
}

function formatDatevRate(raw: string | undefined): string {
  const trimmed = (raw ?? '').trim()
  if (!trimmed) return ''
  return trimmed.includes(',') ? trimmed : trimmed.replace('.', ',')
}

/** Build a DATEV Buchungsstapel EXTF CSV (UTF-8 BOM, `;` delimiter, German decimal comma, 125 columns). */
export function datevCsv(rows: readonly DatevEntry[], meta: DatevMeta = {}): string {
  const now = new Date()
  const stamp = `${now.getUTCFullYear()}${String(now.getUTCMonth() + 1).padStart(2, '0')}${String(now.getUTCDate()).padStart(2, '0')}000000000`
  const { fyStart, pStart, pEnd } = resolvePeriodBounds(rows, meta, now.getUTCFullYear())
  const batchCurrency = resolveBatchCurrency(rows, meta.currency)
  const chartCode = (meta.chartOfAccounts ?? 'skr03') === 'skr04' ? '04' : '03'
  const chart: ChartOfAccounts = chartCode === '04' ? 'skr04' : 'skr03'
  const headerMeta: (string | number)[] = [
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
    batchCurrency,
    '',
    '',
    '',
    '',
    chartCode,
    '',
    '',
    '',
    '',
  ]
  const trailingCount = DATEV_EXTF_COLUMNS.length - 14
  const trailingEmpty = Array.from<string>({ length: trailingCount }).fill('')
  const lines = [
    headerMeta.map(datevCell).join(';'),
    DATEV_EXTF_COLUMNS.map(datevCell).join(';'),
    ...rows.map((row) => {
      const parsedAmount = parseDatevNumber(row.amount)
      const dc = datevDebitCredit(row.debitCredit, parsedAmount)
      const isExpense = row.bookingCategory === 'expense'
      const mapping = row.taxRule
        ? accountMapping(
            chart,
            isExpense ? 'lecturer_invoice' : dc === 'H' ? 'customer_credit_note' : 'customer_invoice',
            row.taxRule,
          )
        : null
      const account = row.account ?? (isExpense ? mapping?.account : mapping?.contraAccount) ?? '10000'
      const contraAccount =
        row.contraAccount ??
        (isExpense ? mapping?.contraAccount : mapping?.account) ??
        (chart === 'skr04' ? '4400' : '8400')
      const buKey = row.buKey !== undefined ? row.buKey : (mapping?.buKey ?? '')
      const baseAmount =
        row.baseAmount !== undefined && String(row.baseAmount).trim() !== ''
          ? datevAmount(parseDatevNumber(row.baseAmount))
          : ''
      return [
        datevAmount(parsedAmount),
        dc,
        (row.currency?.trim() || batchCurrency).toUpperCase(),
        formatDatevRate(row.exchangeRate),
        baseAmount,
        (row.baseCurrency?.trim() ?? '').toUpperCase(),
        account,
        contraAccount,
        buKey,
        datevDayMonth(row.documentDate),
        (row.reference ?? '').slice(0, 36),
        '',
        '',
        row.bookingText.slice(0, 60),
        ...trailingEmpty,
      ]
        .map(datevCell)
        .join(';')
    }),
  ]
  return `\uFEFF${lines.join('\r\n')}\r\n`
}

export function downloadDatevCsv(filename: string, rows: readonly DatevEntry[], meta: DatevMeta = {}) {
  const safeName = filename.endsWith('.csv') ? filename : `${filename}.csv`
  saveBlob(new Blob([datevCsv(rows, meta)], { type: 'text/csv;charset=utf-8' }), safeName)
}
