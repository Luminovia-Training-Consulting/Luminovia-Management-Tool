import type { JsonValue } from '../../shared/generated/rust'
import { z } from 'zod'
import { tableJsonBlob, readTableJson, TableJsonError } from '../../shared/operations/table-json'
import { AttendanceImportError, readSpreadsheetCsv } from '../../shared/operations/table-csv'
import { scopedRpc, type RequestContext } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { saveBlob } from './document-download'
import { buildCsv } from './csv-export'
import { safeRandomUuid } from './random-uuid'
export type TablePayload = { [key: string]: JsonValue }
export type TableRow<T extends TablePayload = TablePayload> = {
  key: string
  payload: T
  rowNumber: number
  columns: string[]
}
export type TableFormat = 'json' | 'xlsx' | 'csv'
export async function downloadTable(
  ctx: RequestContext,
  name: string,
  headers: readonly string[],
  format: TableFormat,
  rows: readonly (readonly string[])[] = [],
) {
  const blob =
    format === 'xlsx'
      ? await (await import('../../shared/spreadsheet')).spreadsheetXlsxTemplate(headers, rows)
      : format === 'json'
        ? tableJsonBlob(headers, rows)
        : new Blob([buildCsv(headers, rows) + '\r\n'], { type: 'text/csv;charset=utf-8' })
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  saveBlob(blob, name + '.' + format)
}
export async function previewTable<T extends { [key: string]: JsonValue }>(
  file: File,
  headers: readonly string[],
  parse: (fields: Record<string, string>) => T,
): Promise<TableRow<T>[]> {
  const name = file.name.toLowerCase()
  const records = name.endsWith('.json')
    ? await readTableJson(file, headers)
    : name.endsWith('.xlsx')
      ? await (await import('../../shared/operations/table-xlsx')).readSpreadsheetXlsx(file, headers)
      : await readSpreadsheetCsv(file, headers)
  if (!records.length) throw new AttendanceImportError(2)
  return records.map(({ rowNumber, columns }) => {
    try {
      const fields = Object.fromEntries(headers.map((key, i) => [key, columns[i] ?? '']))
      return { rowNumber, columns, payload: parse(fields), key: safeRandomUuid() }
    } catch (e) {
      if (!name.endsWith('.json')) throw new AttendanceImportError(rowNumber, { cause: e })
      throw new TableJsonError(
        'JSON_CELL',
        rowNumber,
        e instanceof z.ZodError
          ? String(e.issues[0]?.path[0] ?? 'kind')
          : e instanceof Error && e.message === 'invalid-aliases'
            ? 'aliases'
            : undefined,
      )
    }
  })
}
export async function transferRow(
  ctx: RequestContext,
  kind: 'taxonomy' | 'company' | 'contact',
  scope: string | null,
  row: TableRow,
) {
  const saved = await scopedRpc(ctx, 'import_table_row', {
    p_kind: kind,
    p_scope: scope,
    p_row_key: row.key,
    p_payload: row.payload,
  })
  if (saved !== true) throw new Error('IMPORT_UNCONFIRMED')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
}
export function tableError(reason: unknown) {
  if (reason instanceof AttendanceImportError)
    return 'TABLE_INVALID · Zeile ' + reason.row + ' · Spalten, Zellwerte und Vorlagenformat prüfen.'
  if (reason instanceof TableJsonError)
    return reason.code + ' · Zeile ' + reason.row + (reason.column ? ' · ' + reason.column : '')
  if (reason instanceof SyntaxError)
    return (
      'JSON_SYNTAX · ' +
      (reason.message.match(/position \d+|line \d+ column \d+/gi)?.join(' · ') || 'Ungültige JSON-Datei')
    )
  if (reason instanceof z.ZodError)
    return 'Eingaben prüfen · ' + (reason.issues[0]?.path.join('.') || 'Format')
  if (
    reason instanceof Error &&
    [
      'JSON_TAG_SEPARATOR',
      'JSON_ALIAS_SEPARATOR',
      'invalid-parent',
      'invalid-labels',
      'invalid-aliases',
      'IMPORT_UNCONFIRMED',
    ].includes(reason.message)
  )
    return reason.message
  const status = reason && typeof reason === 'object' && 'status' in reason ? Number(reason.status) : NaN
  const code = z.object({ code: z.string().regex(/^[A-Z_0-9]{3,48}$/) }).safeParse(reason).data?.code
  if (Number.isInteger(status) && status >= 400 && status <= 599) {
    if (status === 401) return 'HTTP_401 · Sitzung abgelaufen. Bitte erneut anmelden.'
    if (status === 403) return 'HTTP_403 · Keine Berechtigung für diesen Import.'
    if (status === 404) return 'HTTP_404 · Ziel oder Schnittstelle nicht gefunden.'
    if (status === 405)
      return 'HTTP_405 · HTTP-Methode wird nicht unterstützt. Bitte Anwendung aktualisieren.'
    if (status === 408) return 'HTTP_408 · Zeitüberschreitung beim Server. Bitte erneut versuchen.'
    if (status === 409) return 'HTTP_409 · Konflikt mit aktuellem Stand. Bitte neu laden und prüfen.'
    if (status === 413) return 'HTTP_413 · Datei oder Anfrage zu groß.'
    if (status === 422) return 'HTTP_422 · Daten wurden abgelehnt. Spalten und Werte prüfen.'
    if (status === 429) return 'HTTP_429 · Zu viele Anfragen. Bitte kurz warten und erneut versuchen.'
    if (status === 500) return 'HTTP_500 · Serverfehler. Bitte später erneut versuchen.'
    if (status === 502 || status === 503 || status === 504)
      return 'HTTP_' + status + ' · Dienst vorübergehend nicht erreichbar. Bitte später erneut versuchen.'
    return 'HTTP_' + status + ' · Berechtigung und aktuellen Stand prüfen.'
  }
  if (code === '42501') return '42501 · Keine Berechtigung für diesen Import.'
  if (code === 'PGRST301') return 'PGRST301 · Sitzung abgelaufen. Bitte erneut anmelden.'
  if (code) return code + ' · Berechtigung und aktuellen Stand prüfen.'
  if (reason instanceof Error && ['AbortError', 'TimeoutError'].includes(reason.name))
    return 'TIMEOUT · Zeitüberschreitung. Bitte aktuellen Stand prüfen und erneut versuchen.'
  if (
    reason instanceof TypeError ||
    (reason instanceof Error &&
      ['Failed to fetch', 'NetworkError', 'Load failed', 'offline'].some((msg) =>
        reason.message.includes(msg),
      ))
  )
    return 'NETWORK_ERROR · Verbindung unterbrochen. Bitte Internetverbindung prüfen und erneut versuchen.'
  return 'TRANSFER_FAILED · Berechtigung und aktuellen Stand prüfen.'
}
