import { saveBlob } from './document-download'
import { accountingExportSchema, type AccountingExport } from './finance-ledger-schema'

/** Escape cell text, line breaks and formula prefixes to keep authored exports from becoming spreadsheet formulas. */
export function csvCell(value: unknown) {
  if (typeof value === 'number' && Number.isFinite(value)) return `"${value}"`
  let text = String(value ?? '').replace(/[\r\n\t]/g, ' ')
  if (/^\s*[=+\-@]/.test(text)) text = `'${text}`
  return `"${text.replaceAll('"', '""')}"`
}

/** Produce UTF-8 CSV with BOM, CRLF and the same safe escaping for every row. */
export function csvText(rows: unknown[][]) {
  return '\uFEFF' + rows.map((row) => row.map(csvCell).join(',')).join('\r\n')
}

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
