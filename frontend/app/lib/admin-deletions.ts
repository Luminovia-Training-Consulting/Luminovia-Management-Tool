import { z } from 'zod'
import { type AdminContext, requireAdminRoute } from './admin'
import { assertCurrent } from './portal-setup'
const kind = z.string().regex(/^[a-z_]{1,40}$/)
const access = z.object({ can_admin: z.boolean(), kinds: z.array(kind) })
const receipt = z.object({
  operation_id: z.guid(),
  kind,
  id: z.guid(),
  status: z.enum(['pending', 'failed', 'completed']),
})
const operations = z.object({ items: z.array(receipt).max(50000) })
const resources = z.object({
  items: z
    .array(
      z.object({
        id: z.guid(),
        kind,
        label: z.string(),
        owner_label: z.string().nullable(),
        can_delete: z.boolean().optional(),
      }),
    )
    .max(25),
  next_cursor: z.guid().nullable(),
})
export type Receipt = z.infer<typeof receipt>
export type ResourcePage = z.infer<typeof resources>
// Only the three read operations. Single-operation execution, preview and confirmation are intentionally absent.
async function get(
  ctx: AdminContext,
  resource: 'access' | 'operations' | 'resources',
  query?: URLSearchParams,
) {
  requireAdminRoute(ctx, '/admin/deletions')
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client.functions.invoke(
    'accounts/v1/deletions/' + resource + (query ? '?' + query.toString() : ''),
    {
      method: 'GET',
      signal,
      headers: { Authorization: 'Bearer ' + session.access_token },
    },
  )
  signal.throwIfAborted()
  if (error) throw new Error(error.context?.status === 403 ? 'denied' : 'unavailable')
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}
async function types(ctx: AdminContext) {
  const info = access.parse(await get(ctx, 'access'))
  if (!info.can_admin) throw new Error('denied')
  return info.kinds
}
export async function deletionStatus(ctx: AdminContext) {
  const kinds = await types(ctx)
  const { items } = operations.parse(await get(ctx, 'operations'))
  return { kinds, items }
}
export async function deletionResources(ctx: AdminContext, selected: string, query: string, cursor?: string) {
  const kinds = await types(ctx)
  if (!kinds.includes(selected)) throw new Error('denied')
  const args = new URLSearchParams({
    kind: selected,
    q: z.string().max(120).parse(query.trim()),
    limit: '25',
  })
  if (cursor) args.set('cursor', z.guid().parse(cursor))
  const page = resources.parse(await get(ctx, 'resources', args))
  if (
    page.items.some((item) => item.kind !== selected || item.id === cursor) ||
    new Set(page.items.map((row) => row.id)).size !== page.items.length ||
    (page.next_cursor && page.next_cursor !== page.items.at(-1)?.id)
  )
    throw new Error('changed')
  return page
}
export const kindNames: Record<string, string> = {
  account: 'Konten',
  announcement: 'Ankündigungen',
  assignment: 'Einsätze',
  availability: 'Verfügbarkeiten',
  building_block: 'Bausteine',
  chat_room: 'Chaträume',
  contract: 'Verträge',
  course_review: 'Kursbewertungen',
  course_run: 'Kursdurchführungen',
  course_session: 'Unterrichtstermine',
  course_template: 'Kursvorlagen',
  document: 'Dateien',
  forum_post: 'Beiträge',
  forum_thread: 'Diskussionen',
  global_event: 'Globale Termine',
  invoice: 'Rechnungen',
  job: 'Aufträge',
  message: 'Nachrichten',
  organisation: 'Unternehmen',
  organisation_contact: 'Ansprechpersonen',
  payment: 'Zahlungen',
  personal_event: 'Persönliche Termine',
  resource_comment: 'Kommentare',
  saved_job_view: 'Gespeicherte Ansichten',
  topic: 'Themen',
  wiki_page: 'Wikiseiten',
}
