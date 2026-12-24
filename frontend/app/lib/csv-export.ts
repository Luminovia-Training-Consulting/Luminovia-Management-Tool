import { saveBlob } from '~/lib/document-download'

const formulaPrefix = /^[=+\-@\t\r]/

/** Escape a single CSV cell with formula-injection neutralization and RFC-4180 quoting for semicolon CSV. */
export function csvCell(value: unknown): string {
  if (value === null || value === undefined) return ''
  let text: string
  if (typeof value === 'number') {
    text = Number.isFinite(value) ? String(value) : ''
  } else if (typeof value === 'boolean' || typeof value === 'bigint') {
    text = String(value)
  } else if (value instanceof Date) {
    text = Number.isNaN(value.getTime()) ? '' : value.toISOString()
  } else {
    const raw = String(value)
    text = formulaPrefix.test(raw) ? `'${raw}` : raw
  }
  return /[";\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text
}

/** Build a UTF-8 BOM semicolon-delimited CSV string with CRLF line endings for German Excel compatibility. */
export function buildCsv(headers: readonly string[], rows: readonly (readonly unknown[])[]): string {
  const lines = [headers.map(csvCell).join(';'), ...rows.map((row) => row.map(csvCell).join(';'))]
  return `\uFEFF${lines.join('\r\n')}`
}

/** Trigger a client-side download of a UTF-8 BOM semicolon-delimited CSV file. */
export function downloadCsv(
  filename: string,
  headers: readonly string[],
  rows: readonly (readonly unknown[])[],
): void {
  const csv = buildCsv(headers, rows)
  const safeName = filename.toLowerCase().endsWith('.csv') ? filename : `${filename}.csv`
  saveBlob(new Blob([csv], { type: 'text/csv;charset=utf-8' }), safeName)
}

/** Trigger a client-side download of a formatted JSON file. */
export function downloadJson(value: unknown, filename: string, space: number | undefined = 2): void {
  const safeName = filename.toLowerCase().endsWith('.json') ? filename : `${filename}.json`
  const text = JSON.stringify(value, null, space)
  saveBlob(new Blob([text], { type: 'application/json;charset=utf-8' }), safeName)
}
