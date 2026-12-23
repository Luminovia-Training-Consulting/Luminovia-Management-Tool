import { z } from 'zod'
import { scopedRpc as rpc, type RequestContext } from './scoped-rpc'
import { ensureProgress, type DocumentCursor } from './profile'
import type { UploadTarget } from './document-upload'
import { getNumberFormatter } from './format-cache'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })
const cursor = z.object({ at: instant, id: uuid })
const file = z.object({
  id: uuid,
  owner_id: uuid,
  uploaded_by: uuid,
  scope: z.enum(['personal', 'room', 'job_before', 'job_after']),
  kind: z.string(),
  room_id: uuid.nullable(),
  job_id: uuid.nullable(),
  original_name: z.string(),
  mime_type: z.string(),
  size_bytes: z.int().nonnegative(),
  status: z.string(),
  current_version_id: uuid.nullable(),
  created_at: instant,
  deleted_at: z.null(),
})
const labels = z.object({
  personal_tags: z.array(z.string()),
  personal_folder: z.string(),
  personal_version: z.int().nonnegative(),
})
const discovery = z.object({
  items: z.array(file.extend(labels.shape)).max(40),
  next_cursor: cursor.nullable(),
  has_more: z.boolean(),
})
const version = z.object({
  id: uuid,
  version: z.int().positive(),
  status: z.string(),
  created_at: instant,
  original_name: z.string(),
  sha256: z
    .string()
    .regex(/^[0-9a-f]{64}$/)
    .nullable(),
})
export type LibraryFile = z.infer<typeof file> & Partial<z.infer<typeof labels>>
export type FileVersion = z.infer<typeof version>
export const kinds = {
  material: 'Material',
  certificate: 'Zertifikat',
  cv: 'Lebenslauf',
  invoice: 'Rechnung',
  contract: 'Vertrag',
  chat: 'Chat',
  avatar: 'Profilbild',
}
export const scopes = {
  personal: 'Persönlich',
  room: 'Chat',
  job_before: 'Vor Auftragsannahme',
  job_after: 'Nach Auftragsannahme',
}
export const statuses: Record<string, string> = {
  clean: 'Geprüft',
  scanning: 'In Prüfung',
  quarantined: 'Quarantäne',
  rejected: 'Abgelehnt',
  scan_error: 'Prüfung fehlgeschlagen',
}
export const fileSize = (bytes: number) =>
  getNumberFormatter('de', { maximumFractionDigits: 1 }).format(bytes / 1024) + ' KiB'
export function fileLink(base: string, id: string) {
  const url = new URL(base)
  url.search = ''
  url.hash = 'document=' + uuid.parse(id)
  return url.href
}
export function linkedFile(hash: string, legacy?: unknown) {
  const input = new URLSearchParams(hash.slice(1)).get('document') ?? legacy
  return input === undefined ? undefined : uuid.parse(input).toLowerCase()
}
export interface FileFilters {
  search: string
  tag: string
  folder: string
  mine: boolean
  kind: string
}
export async function discoverFiles(ctx: RequestContext, filters: FileFilters, before?: DocumentCursor) {
  const owner = filters.mine ? ctx.session.user.id : null
  const data = await rpc(ctx, 'document_discovery', {
    p_search: filters.search.trim(),
    p_tag: filters.tag.trim(),
    p_folder: filters.folder.trim() || null,
    p_owner: owner,
    p_kind: filters.kind,
    p_job: null,
    p_before_at: before?.at ?? null,
    p_before_id: before?.id ?? null,
    p_limit: 40,
  })
  const page = discovery.parse(data)
  let last = before
  for (const row of page.items) {
    if ((owner && row.owner_id !== owner) || (filters.kind && row.kind !== filters.kind))
      throw new Error('file_scope')
    const current = { at: row.created_at, id: row.id }
    ensureProgress(last, current)
    last = current
  }
  if (
    page.has_more !== !!page.next_cursor ||
    (page.next_cursor &&
      (!page.items.length || page.next_cursor.id !== last?.id || page.next_cursor.at !== last.at))
  )
    throw new Error('file_cursor')
  if (page.next_cursor) ensureProgress(before, page.next_cursor)
  return page
}
const archived = z.object({ id: uuid, original_name: z.string(), archived_at: instant })
export type ArchivedFile = z.infer<typeof archived>
export async function archivePage(ctx: RequestContext, last?: ArchivedFile) {
  const page = z
    .array(archived)
    .max(30)
    .parse(
      await rpc(ctx, 'archived_personal_materials', {
        p_before_id: last?.id ?? null,
        p_before_at: last?.archived_at ?? null,
        p_limit: 30,
      }),
    )
  let previous = last
  for (const row of page) {
    ensureProgress(previous && { id: previous.id, at: previous.archived_at }, {
      id: row.id,
      at: row.archived_at,
    })
    previous = row
  }
  return page
}
export async function restoreFile(ctx: RequestContext, item: ArchivedFile) {
  await rpc(ctx, 'restore_personal_material', { p_id: uuid.parse(item.id) })
}
export async function exactFile(ctx: RequestContext, id: string) {
  const [item] = z
    .tuple([file])
    .parse(await rpc(ctx, 'document_index', { p_lookup: 'documents', ids: [uuid.parse(id)] }))
  if (item.id !== id) throw new Error('file_scope')
  return item
}
export async function currentFile(ctx: RequestContext, item: LibraryFile) {
  const fresh = await exactFile(ctx, item.id)
  for (const key of [
    'owner_id',
    'scope',
    'job_id',
    'room_id',
    'current_version_id',
    'kind',
    'original_name',
    'status',
  ] as const)
    if (fresh[key] !== item[key]) throw new Error('changed')
  return fresh
}
export async function versions(ctx: RequestContext, document: string, before?: number) {
  const rows = z
    .array(version)
    .max(250)
    .parse(
      await rpc(ctx, 'document_index', {
        p_lookup: 'versions',
        document: uuid.parse(document),
        version: null,
        before: before ?? null,
      }),
    )
  let previous = before ?? Infinity
  const seen = new Set<string>()
  for (const row of rows) {
    if (row.version >= previous || seen.has(row.id)) throw new Error('file_cursor')
    previous = row.version
    seen.add(row.id)
  }
  return rows
}
export async function pinnedVersion(ctx: RequestContext, item: LibraryFile, selected: FileVersion) {
  const [pinned] = z.tuple([version]).parse(
    await rpc(ctx, 'document_index', {
      p_lookup: 'versions',
      document: uuid.parse(item.id),
      version: uuid.parse(selected.id),
      before: null,
    }),
  )
  if (
    !pinned.sha256 ||
    pinned.status !== 'clean' ||
    pinned.id !== selected.id ||
    pinned.sha256 !== selected.sha256 ||
    pinned.version !== selected.version
  )
    throw new Error('changed')
  return { documentId: item.id, versionId: pinned.id, name: pinned.original_name, sha256: pinned.sha256 }
}
export async function saveLabels(ctx: RequestContext, item: LibraryFile, folder: string, tags: string[]) {
  const text = z
    .string()
    .trim()
    .regex(/^[^\p{Cc}]*$/u)
  const payload = {
    folder: text.max(80).parse(folder),
    tags: z.array(text.min(1).max(60)).max(20).parse(tags),
  }
  return z.object({ folder: z.string(), tags: z.array(z.string()), version: z.int().positive() }).parse(
    await rpc(ctx, 'save_document_organisation', {
      p_document_id: uuid.parse(item.id),
      p_payload: payload,
      p_expected_version: z.int().nonnegative().parse(item.personal_version),
    }),
  )
}
export function validateDocumentName(name: string) {
  return z
    .string()
    .trim()
    .min(1)
    .max(200)
    .regex(/^[^/\\\p{Cc}]+$/u)
    .parse(name)
}
export function canManageLecturerFile(
  ctx: RequestContext,
  item: Pick<LibraryFile, 'owner_id' | 'scope' | 'kind'>,
) {
  return (
    item.owner_id !== ctx.session.user.id &&
    item.scope === 'personal' &&
    (item.kind === 'cv' || item.kind === 'certificate') &&
    ctx.permissions.includes('users.manage') &&
    ctx.permissions.includes('qualifications.verify') &&
    ctx.permissions.includes('users.roles.manage')
  )
}
export function canArchiveFile(ctx: RequestContext, item: LibraryFile) {
  return (
    item.owner_id === ctx.session.user.id ||
    (ctx.permissions.includes('jobs.manage') && (item.scope === 'job_before' || item.scope === 'job_after'))
  )
}
export async function renameFile(
  ctx: RequestContext,
  item: LibraryFile,
  name: string,
  archive: boolean,
  options?: { managed?: boolean },
) {
  const allowedManaged = options?.managed === true && canManageLecturerFile(ctx, item)
  if (
    archive
      ? !canArchiveFile(ctx, item) && !allowedManaged
      : item.owner_id !== ctx.session.user.id && !allowedManaged
  )
    throw new Error('denied')
  const title = validateDocumentName(archive ? item.original_name : name)
  await currentFile(ctx, item)
  await rpc(ctx, 'rename_document', { p_id: item.id, p_name: title, p_delete: archive })
}
export async function renameManagedProfileFile(
  ctx: RequestContext,
  item: Pick<
    LibraryFile,
    'id' | 'owner_id' | 'scope' | 'kind' | 'status' | 'original_name' | 'current_version_id'
  >,
  name: string,
  archive: boolean,
) {
  if (!canManageLecturerFile(ctx, item)) throw new Error('denied')
  const title = validateDocumentName(archive ? item.original_name : name)
  const fresh = await exactFile(ctx, item.id)
  if (
    fresh.owner_id !== item.owner_id ||
    fresh.scope !== item.scope ||
    fresh.kind !== item.kind ||
    fresh.status !== item.status ||
    fresh.original_name !== item.original_name ||
    fresh.current_version_id !== item.current_version_id
  )
    throw new Error('changed')
  await rpc(ctx, 'rename_document', { p_id: fresh.id, p_name: title, p_delete: archive })
}
export function replacement(
  ctx: RequestContext,
  item: LibraryFile,
  teaching: boolean,
): UploadTarget | undefined {
  if (item.owner_id !== ctx.session.user.id || !item.current_version_id) return
  const { kind, scope, id: replaceId } = item
  if (
    scope === 'personal' &&
    (kind === 'material' ||
      kind === 'contract' ||
      kind === 'cv' ||
      kind === 'certificate' ||
      (kind === 'invoice' && teaching))
  )
    return { scope, kind, replaceId }
  if (
    (scope === 'job_before' || scope === 'job_after') &&
    kind === 'material' &&
    item.job_id &&
    ctx.permissions.includes('jobs.manage')
  )
    return { scope, kind, jobId: item.job_id, replaceId }
  return undefined
}
const job = z.object({
  id: uuid,
  title: z.string(),
  customer_name: z.string(),
  starts_at: instant.nullable(),
})
const jobCursor = cursor.extend({ fingerprint: z.string().regex(/^[a-f0-9]{32}$/) })
export type FileJob = z.infer<typeof job>
export type JobCursor = z.infer<typeof jobCursor>
export async function attachmentJobs(
  ctx: RequestContext,
  search: string,
  before: JobCursor | null = null,
  selected: string | null = null,
) {
  if (!ctx.permissions.includes('jobs.manage')) throw new Error('denied')
  const page = z
    .object({
      items: z.array(job).max(40),
      selected: job.nullable(),
      has_more: z.boolean(),
      next_cursor: jobCursor.nullable(),
    })
    .parse(
      await rpc(ctx, 'job_picker', {
        p_purpose: 'job_attachment',
        p_search: search.trim(),
        p_cursor: before,
        p_limit: 40,
        p_selected_id: selected,
      }),
    )
  if (
    page.has_more !== !!page.next_cursor ||
    (page.next_cursor && (!page.items.length || before?.id === page.next_cursor.id)) ||
    (selected && page.selected?.id !== selected)
  )
    throw new Error('changed')
  return page
}
