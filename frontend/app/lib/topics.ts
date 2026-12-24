import type {
  SaveTaxonomyTopicInput,
  SetTaxonomyTopicArchivedInput,
  TaxonomyCatalogueInput,
} from '../../shared/generated/rust'
import { z } from 'zod'
import {
  taxonomyPayload,
  taxonomyColumns,
  type TaxonomyFormValues,
  type TaxonomyTopic,
} from '../../shared/operations/taxonomy'
import { tableJsonBlob } from '../../shared/operations/table-json'
import { maxAttendanceImportRows } from '../../shared/operations/table-limit'
import { previewTable, transferRow } from './table-transfer'
export { tableError as topicError } from './table-transfer'
import { requireAdminRoute, type AdminContext } from './admin'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { saveBlob } from './document-download'
import { fetchPortalQuery, invalidatePortalQueries } from './query-client'
export type {
  SaveTaxonomyTopicInput,
  SetTaxonomyTopicArchivedInput,
  TaxonomyCatalogueInput,
  TaxonomyTopic,
  TaxonomyFormValues,
}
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
  const args = {
    p_search: search.trim(),
    p_kind: kind,
    p_include_archived: archived,
  }
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: 'taxonomy:' + JSON.stringify(args),
      ttlMs: 30_000,
      signal: ctx.signal,
    },
    async (signal) => {
      const data = await scopedRpc({ ...ctx, signal }, 'taxonomy_catalogue', args)
      const items = z.array(entry).max(500).parse(data)
      if (!archived && items.some((row) => row.archived_at)) throw new Error('denied')
      return items
    },
  )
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
  invalidatePortalQueries('taxonomy:')
}
export async function archiveTopic(ctx: AdminContext, topic: TaxonomyTopic) {
  requireAdminRoute(ctx, '/topics')
  await scopedRpc(ctx, 'set_taxonomy_topic_archived', {
    p_id: topic.id,
    p_version: topic.version,
    p_archived: !topic.archived_at,
  })
  await assertCurrent(ctx.client, ctx.session)
  invalidatePortalQueries('taxonomy:')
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
export function topicPreview(file: File) {
  return previewTable(file, taxonomyColumns, (fields) =>
    taxonomyPayload({
      label_de: fields.label_de ?? '',
      label_en: fields.label_en ?? '',
      kind: z.enum(['topic', 'tool', 'language']).parse(fields.kind),
      aliases: fields.aliases ?? '',
      description_de: fields.description_de ?? '',
      description_en: fields.description_en ?? '',
      parent_id: '',
    }),
  )
}
export type TopicRow = Awaited<ReturnType<typeof topicPreview>>[number]
export async function importTopic(ctx: AdminContext, row: TopicRow) {
  requireAdminRoute(ctx, '/topics')
  await transferRow(ctx, 'taxonomy', null, row)
  invalidatePortalQueries('taxonomy:')
}

/** Assign a topic to a lecturer's expertise; the backend enforces the delegation rules. */
export async function assignLecturerTopic(ctx: AdminContext, userId: string, topicId: string) {
  await assertCurrent(ctx.client, ctx.session)
  await scopedRpc(ctx, 'set_lecturer_expertise', {
    p_user_id: z.uuid().parse(userId),
    p_topic_id: z.uuid().parse(topicId),
    p_selected: true,
  })
}
