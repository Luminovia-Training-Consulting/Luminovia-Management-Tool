import { z } from 'zod'
import { tableJsonBlob, readTableJson, TableJsonError } from '../../shared/operations/table-json'
import { AttendanceImportError, readSpreadsheetCsv } from '../../shared/operations/table-csv'
import { scopedRpc, type RequestContext } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { saveBlob } from './document-download'
export type TableRow<T extends object = object> = {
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
        : new Blob([headers.join(',') + '\r\n'], { type: 'text/csv;charset=utf-8' })
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  saveBlob(blob, name + '.' + format)
}
export async function previewTable<T extends object>(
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
      return { rowNumber, columns, payload: parse(fields), key: crypto.randomUUID() }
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
  const code = z.object({ code: z.string().regex(/^[A-Z_0-9]{3,48}$/) }).safeParse(reason).data?.code
  return (code ?? 'TRANSFER_FAILED') + ' · Berechtigung und aktuellen Stand prüfen.'
}
