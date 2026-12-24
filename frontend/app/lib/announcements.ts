import { z } from 'zod'
import { dateTime, resolveScheduleWindow } from '../../shared/courses/dates'
import { addCalendarDays, parseIsoOffsetEpochMs, validZone } from '../../shared/courses/instants'
import { getDateTimeFormatter } from './format-cache'
import {
  adminAnnouncementPageSchema,
  adminAnnouncementSchema,
  announcementFormSchema,
  announcementInstant,
  announcementPageSchema,
  announcementSchema,
  type AnnouncementForm,
  type AnnouncementCursor,
  type AnnouncementSummary,
  type AdminAnnouncement,
  type Announcement,
  type Revision,
} from '../../shared/announcements/schema'
export * from '../../shared/announcements/schema'
export type NoticeRequest = (name: string, args: Record<string, unknown>) => Promise<unknown>
export const audienceLabels = {
  admin: 'Administration',
  management: 'Management',
  senior_lecturer: 'Leitende Dozenten',
  lecturer: 'Dozenten',
  participant: 'Teilnehmende',
  client: 'Unternehmen',
  owner: 'Frühere Eigentümerrolle',
}
export const states = { draft: 'Entwurf', published: 'Veröffentlicht', archived: 'Archiviert' }
export const actions = {
  save: 'Entwurf speichern',
  publish: 'Veröffentlichen',
  archive: 'Archivieren',
  recover: 'Wiederherstellen',
}
export const noticeDenied = (reason: unknown) =>
  typeof reason === 'object' &&
  reason !== null &&
  (('status' in reason && (reason.status === 403 || reason.status === 401)) ||
    ('code' in reason && reason.code === '42501'))
export function visible(item: Pick<Announcement, 'starts_at' | 'ends_at'>, time = Date.now()) {
  return Date.parse(item.starts_at) <= time && Date.parse(item.ends_at) > time
}
export function displayRange(item: Revision | Announcement) {
  return (
    dateTime(item.starts_at, 'de', item.time_zone) +
    ' – ' +
    dateTime(item.ends_at, 'de', item.time_zone) +
    ' · ' +
    item.time_zone
  )
}
function listArgs(search: string, cursor?: AnnouncementCursor) {
  return {
    p_search: z.string().trim().max(160).parse(search),
    p_before_at: cursor?.at ?? null,
    p_before_id: cursor?.id ?? null,
    p_limit: 20,
  }
}
function guard(allowed: boolean) {
  if (!allowed) throw Object.assign(new Error('announcement_denied'), { status: 403 })
}
export async function notices(
  request: NoticeRequest,
  search = '',
  cursor?: AnnouncementCursor,
  banner = false,
) {
  const limit = banner ? 3 : 20
  const data = announcementPageSchema.parse(
    await request('announcements', { ...listArgs(search, cursor), p_limit: limit, p_unacknowledged: banner }),
  )
  guard(data.items.length <= limit && !data.items.some((item) => banner && item.acknowledged_at !== null))
  return data
}
export async function noticeRevision(request: NoticeRequest, revision: string) {
  const key = z.uuid().parse(revision).toLowerCase()
  const result = announcementSchema.parse(await request('announcement', { p_revision_id: key }))
  guard(result.id === key)
  return result
}
export async function acknowledge(request: NoticeRequest, item: Announcement) {
  guard(!item.acknowledged_at && visible(item))
  return announcementInstant.parse(
    await request('acknowledge_announcement', { p_revision_id: z.uuid().parse(item.id) }),
  )
}
export async function adminNotices(
  request: NoticeRequest,
  allowed: boolean,
  search: string,
  status: string,
  cursor?: AnnouncementCursor,
) {
  guard(allowed)
  return adminAnnouncementPageSchema.parse(
    await request('admin_announcements', {
      ...listArgs(search, cursor),
      p_state: z.enum(['', 'draft', 'published', 'archived']).parse(status),
    }),
  )
}
export async function noticeDetail(request: NoticeRequest, allowed: boolean, row: AnnouncementSummary) {
  guard(allowed)
  const item = adminAnnouncementSchema.parse(await request('admin_announcement', { p_id: row.id }))
  guard(
    item.id === row.id &&
      item.draft.announcement_id === row.id &&
      (!item.published || item.published.announcement_id === row.id),
  )
  if (
    item.version !== row.version ||
    item.draft.id !== row.draft_revision_id ||
    row.published_revision_id !== (item.published?.id ?? null)
  )
    throw new Error('conflict')
  return item
}
export function formDefaults(source?: Revision): AnnouncementForm {
  const zone = source?.time_zone ?? 'Europe/Berlin'
  const local = (value: string | number) => {
    const ms =
      typeof value === 'number'
        ? value
        : (parseIsoOffsetEpochMs(value) ??
          (/[zZ]|[+-]\d{2}:\d{2}$/.test(value) ? Number.NaN : Date.parse(value)))
    if (!Number.isFinite(ms) || !validZone(zone)) return ''
    const parts = getDateTimeFormatter('en-US', {
      timeZone: zone,
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    }).formatToParts(ms)
    let year = ''
    let month = ''
    let day = ''
    let hour = ''
    let minute = ''
    for (const part of parts) {
      if (part.type === 'year') year = part.value
      else if (part.type === 'month') month = part.value
      else if (part.type === 'day') day = part.value
      else if (part.type === 'hour') hour = part.value
      else if (part.type === 'minute') minute = part.value
    }
    return `${year}-${month}-${day}T${hour === '24' ? '00' : hour}:${minute}`
  }
  const nowMs = Date.now()
  const nowLocal = local(nowMs)
  const [nowDate = '', nowTime = ''] = nowLocal.split('T')
  return {
    title_de: source?.title_de ?? '',
    title_en: source?.title_en ?? '',
    body_de: source?.body_de ?? '',
    body_en: source?.body_en ?? '',
    important: source?.important ?? false,
    audience_roles: source?.audience_roles.filter((role) => role !== 'owner') ?? [],
    time_zone: zone,
    starts_at: source ? local(source.starts_at) : local(nowMs - 60_000),
    ends_at: source ? local(source.ends_at) : nowDate ? `${addCalendarDays(nowDate, 7)}T${nowTime}` : '',
  }
}
export type NoticeChange =
  | { action: 'save'; values: AnnouncementForm; confirmed: boolean }
  | { action: 'publish' | 'archive' | 'recover' }
export function noticeCommand(allowed: boolean, change: NoticeChange, source?: AdminAnnouncement) {
  guard(allowed)
  const args = { p_id: source?.id ?? null, p_action: change.action, p_expected_version: source?.version ?? 0 }
  if (change.action === 'save') {
    guard(!source?.archived_at && (!source?.draft.audience_roles.includes('owner') || change.confirmed))
    const data = announcementFormSchema.parse(change.values)
    const times = resolveScheduleWindow(data, source?.draft)
    if (!times || new Set(data.audience_roles).size !== data.audience_roles.length)
      throw new Error('invalid-window')
    return { ...args, p_payload: { ...data, ...times } }
  }
  guard(!!source && !!source.archived_at === (change.action === 'recover'))
  if (change.action === 'publish') {
    guard(
      !!source && source.draft.id !== source.published?.id && !source.draft.audience_roles.includes('owner'),
    )
    if (!source || !visible(source.draft)) throw new Error('invalid-window')
  }
  return { ...args, p_payload: {} }
}
export async function sendNotice(
  request: NoticeRequest,
  args: ReturnType<typeof noticeCommand>,
  key: string,
) {
  const result = adminAnnouncementSchema.parse(
    await request('manage_announcement', { ...args, p_request_id: z.uuid().parse(key) }),
  )
  guard(
    (!args.p_id || result.id === args.p_id) &&
      result.version === args.p_expected_version + 1 &&
      result.draft.announcement_id === result.id,
  )
  return result
}
