import { z } from 'zod'
import {
  taxonomyPayload,
  taxonomyColumns,
  type TaxonomyFormValues,
  type TaxonomyTopic,
} from '../../shared/operations/taxonomy'
import { tableJsonBlob, readTableJson, TableJsonError } from '../../shared/operations/table-json'
import { maxAttendanceImportRows } from '../../shared/operations/table-limit'
import { AttendanceImportError, readSpreadsheetCsv } from '../../shared/operations/table-csv'
import { requireAdminRoute, type AdminContext } from './admin'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { saveBlob } from './document-download'
export type { TaxonomyTopic, TaxonomyFormValues }
export const topicLabels = { topic: 'Thema', tool: 'Werkzeug', language: 'Sprache' }
export const batchSize = maxAttendanceImportRows
const entry = z.object({
  id: z.uuid(),
  version: z.int().nonnegative(),
  label_de: z.string(),
  label_en: z.string(),
  description_de: z.string(),
  description_en: z.string(),
  aliases: z.array(z.string()),
  parent_id: z.uuid().nullable(),
  kind: z.enum(['topic', 'tool', 'language']),
  archived_at: z.string().nullable(),
  related_courses: z.array(z.object({ id: z.uuid(), title: z.string() })),
})
export async function catalogue(ctx: AdminContext, search: string, kind: string, archived: boolean) {
  if (archived) requireAdminRoute(ctx, '/topics')
  const data = await scopedRpc(ctx, 'taxonomy_catalogue', {
    p_search: search.trim(),
    p_kind: kind,
    p_include_archived: archived,
  })
  const items = z.array(entry).max(500).parse(data)
  if (!archived && items.some((row) => row.archived_at)) throw new Error('denied')
  return items
}
export function topicDraft(topic?: TaxonomyTopic): TaxonomyFormValues {
  if (topic?.aliases.some((alias) => alias.includes(','))) throw new Error('JSON_ALIAS_SEPARATOR')
  return {
    label_de: topic?.label_de ?? '',
    label_en: topic?.label_en ?? '',
    kind: topic?.kind ?? 'topic',
    aliases: topic?.aliases.join(', ') ?? '',
    parent_id: topic?.parent_id ?? '',
    description_de: topic?.description_de ?? '',
    description_en: topic?.description_en ?? '',
  }
}
export async function saveTopic(
  ctx: AdminContext,
  topic: TaxonomyTopic | undefined,
  draft: TaxonomyFormValues,
) {
  requireAdminRoute(ctx, '/topics')
  const payload = taxonomyPayload(draft)
  if (
    payload.parent_id &&
    (payload.parent_id === topic?.id || !z.uuid().safeParse(payload.parent_id).success)
  )
    throw new Error('invalid-parent')
  const id = z.uuid().parse(
    await scopedRpc(ctx, 'save_taxonomy_topic', {
      p_id: topic?.id ?? null,
      p_payload: payload,
      p_version: topic?.version ?? 0,
    }),
  )
  if (topic && id !== topic.id) throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
}
export async function archiveTopic(ctx: AdminContext, topic: TaxonomyTopic) {
  requireAdminRoute(ctx, '/topics')
  await scopedRpc(ctx, 'set_taxonomy_topic_archived', {
    p_id: topic.id,
    p_version: topic.version,
    p_archived: !topic.archived_at,
  })
  await assertCurrent(ctx.client, ctx.session)
}
export function topicBlob(items: TaxonomyTopic[]) {
  return tableJsonBlob(
    taxonomyColumns,
    items
      .filter((t) => !t.archived_at)
      .map((t) => {
        const values = topicDraft(t)
        taxonomyPayload(values)
        return taxonomyColumns.map((key) => values[key])
      }),
  )
}
export async function exportTopics(ctx: AdminContext, items: TaxonomyTopic[], start: number) {
  requireAdminRoute(ctx, '/topics')
  const part = items.slice(start, start + batchSize)
  const blob = topicBlob(part)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  saveBlob(blob, 'taxonomy-' + (start + 1) + '-' + (start + part.length) + '.json')
}
export async function topicTemplate(
  ctx: AdminContext,
  format: 'csv' | 'xlsx' | 'json',
  pending: TopicRow[] = [],
) {
  requireAdminRoute(ctx, '/topics')
  const rows = pending.map((row) =>
    taxonomyColumns.map((key) => (key === 'aliases' ? row.payload.aliases.join(', ') : row.payload[key])),
  )
  const blob =
    format === 'xlsx'
      ? await (await import('../../shared/spreadsheet')).spreadsheetXlsxTemplate(taxonomyColumns, rows)
      : format === 'json'
        ? tableJsonBlob(taxonomyColumns, rows)
        : new Blob([taxonomyColumns.join(',') + '\r\n'], { type: 'text/csv;charset=utf-8' })
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  saveBlob(blob, 'taxonomy-' + (pending.length ? 'pending' : 'template') + '.' + format)
}
export async function topicPreview(file: File) {
  const filename = file.name.toLowerCase()
  const rows = filename.endsWith('.json')
    ? await readTableJson(file, taxonomyColumns)
    : filename.endsWith('.xlsx')
      ? await (await import('../../shared/operations/table-xlsx')).readSpreadsheetXlsx(file, taxonomyColumns)
      : await readSpreadsheetCsv(file, taxonomyColumns)
  if (!rows.length) throw new AttendanceImportError(2)
  return rows.map(({ columns, rowNumber }) => {
    const [label_de = '', label_en = '', kind = '', aliases = '', description_de = '', description_en = ''] =
      columns
    try {
      const payload = taxonomyPayload({
        label_de,
        label_en,
        kind: z.enum(['topic', 'tool', 'language']).parse(kind),
        aliases,
        description_de,
        description_en,
        parent_id: '',
      })
      return { key: crypto.randomUUID(), payload, rowNumber }
    } catch (e) {
      if (!filename.endsWith('.json')) throw new AttendanceImportError(rowNumber, { cause: e })
      throw new TableJsonError(
        'JSON_CELL',
        rowNumber,
        e instanceof z.ZodError ? String(e.issues[0]?.path[0] ?? 'kind') : 'aliases',
      )
    }
  })
}
export type TopicRow = Awaited<ReturnType<typeof topicPreview>>[number]
export async function importTopic(ctx: AdminContext, row: TopicRow) {
  requireAdminRoute(ctx, '/topics')
  const saved = await scopedRpc(ctx, 'import_table_row', {
    p_kind: 'taxonomy',
    p_scope: null,
    p_row_key: row.key,
    p_payload: row.payload,
  })
  if (saved !== true) throw new Error('IMPORT_UNCONFIRMED')
  await assertCurrent(ctx.client, ctx.session)
}
export function topicError(reason: unknown) {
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
      'JSON_ALIAS_SEPARATOR',
      'invalid-parent',
      'invalid-labels',
      'invalid-aliases',
      'IMPORT_UNCONFIRMED',
    ].includes(reason.message)
  )
    return reason.message
  const code = z.object({ code: z.string().regex(/^[A-Z_0-9]{3,48}$/) }).safeParse(reason).data?.code
  return (code ?? 'TOPIC_FAILED') + ' · Berechtigung und aktuellen Stand prüfen.'
}
