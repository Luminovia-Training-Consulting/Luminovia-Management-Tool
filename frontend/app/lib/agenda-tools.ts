import { z } from 'zod'
import { resolveScheduleWindow, validZone, firstLocalInstant } from '../../shared/courses/dates'
import {
  addCalendarDays,
  diffCalendarDays,
  parseCivilDate,
  parseIsoOffsetEpochMs,
} from '../../shared/courses/instants'
import {
  globalEventSchema,
  globalEventsPageSchema,
  validEventLink,
  type GlobalEvent,
} from '../../shared/calendar/publications-schema'
import {
  calendarInvitationRecipients,
  calendarInvitationRoster,
  calendarResponse,
  ownCalendarInvitations,
} from '../../shared/calendar/invitations-schema'
import {
  calendarSubscriptionSchema,
  calendarImportJson,
  calendarImportReceipt,
  calendarExportSchema,
  calendarJsonLimit,
} from '../../shared/calendar/schema'
import { calendarFile } from '../../shared/calendar/ical'
import { courseRpc } from './course-request'
import { getDateTimeFormatter } from './format-cache'
import type { TemplateContext } from './template-library'
import { safeRandomUuid } from './random-uuid'

export function agendaRange(from: string, through: string, zone: string) {
  const validFrom = z.iso.date().parse(from)
  const validThrough = z.iso.date().parse(through)
  const parsedFrom = parseCivilDate(validFrom)
  const untilIso = addCalendarDays(validThrough, 1)
  const parsedUntil = parseCivilDate(untilIso)
  const days = diffCalendarDays(validFrom, untilIso)
  if (!validZone(zone) || !parsedFrom || !parsedUntil || days <= 0 || days > 732)
    throw new Error('invalid_window')
  const start = firstLocalInstant({ ...parsedFrom, hour: 0, minute: 0, second: 0 }, zone)
  const end = firstLocalInstant({ ...parsedUntil, hour: 0, minute: 0, second: 0 }, zone)
  if (!start || !end) throw new Error('invalid_window')
  return { start, end }
}
export async function exportCalendar(
  ctx: TemplateContext,
  from: string,
  through: string,
  zone: string,
  includePrivate: boolean,
) {
  if (from.slice(0, 7) !== through.slice(0, 7)) throw new Error('invalid_window')
  const { start, end } = agendaRange(from, through, zone)
  const raw = await courseRpc(ctx, 'export_my_calendar', {
    p_from: start.toISOString(),
    p_until: end.toISOString(),
    p_include_private: includePrivate,
  })
  const data = calendarExportSchema.parse(raw)
  if (!includePrivate && data.some((row) => row.kind === 'private')) throw new Error('denied')
  return calendarFile(data, 'Mein Kalender')
}
export async function parseImport(
  file: File,
  zone: string,
  from: string,
  through: string,
  signal: AbortSignal,
) {
  const json = /\.json$/i.test(file.name)
  if ((!json && !/\.ics$/i.test(file.name)) || file.size > (json ? calendarJsonLimit : 2000000))
    throw new Error('invalid_file')
  agendaRange(from, through, zone)
  const contents = await file.text()
  signal.throwIfAborted()
  const { previewCalendarImport } = await import('../../shared/calendar/import-ical-preview')
  const p_events = await previewCalendarImport([contents, zone, from, through, 'Ohne Titel', json], signal)
  return calendarImportJson.parse({ p_events })
}
export type CalendarPreview = z.infer<typeof calendarImportJson>
export async function importCalendar(ctx: TemplateContext, preview: CalendarPreview) {
  const request = calendarImportJson.parse(preview)
  const result = calendarImportReceipt.parse(await courseRpc(ctx, 'import_my_calendar', request))
  if (result.created + result.skipped !== request.p_events.length) throw new Error('unconfirmed')
  return result
}
export type Subscription = z.infer<typeof calendarSubscriptionSchema>
export function subscriptions(ctx: TemplateContext) {
  return courseRpc(ctx, 'my_calendar_subscriptions').then((raw) =>
    z.array(calendarSubscriptionSchema).parse(raw),
  )
}
export function subscriptionKey() {
  return {
    token: Array.from(crypto.getRandomValues(new Uint8Array(32)), (b) =>
      b.toString(16).padStart(2, '0'),
    ).join(''),
    request: safeRandomUuid(),
  }
}
export async function rotateFeed(
  ctx: TemplateContext,
  base: string,
  row: Subscription | undefined,
  label: string,
  personal: boolean,
  key: ReturnType<typeof subscriptionKey>,
) {
  const url = new URL(base.replace(/\/$/, '') + '/functions/v1/calendar-feed')
  if (
    (url.protocol !== 'https:' &&
      !(url.protocol === 'http:' && ['127.0.0.1', 'localhost'].includes(url.hostname))) ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    row?.revoked_at
  )
    throw new Error('denied')
  const args = {
    p_id: row?.id ?? null,
    p_label: z.string().trim().min(1).max(80).parse(label),
    p_include_private: personal,
    p_token: z
      .string()
      .regex(/^[0-9a-f]{64}$/)
      .parse(key.token),
    p_expected_version: row?.version ?? 0,
    p_client_id: z.uuid().parse(key.request),
  }
  const result = calendarSubscriptionSchema.parse(await courseRpc(ctx, 'save_calendar_subscription', args))
  if (
    result.revoked_at ||
    result.label !== args.p_label ||
    result.include_private !== personal ||
    (row && result.id !== row.id) ||
    result.version !== args.p_expected_version + 1
  )
    throw new Error('unconfirmed')
  ctx.signal.throwIfAborted()
  url.searchParams.set('token', key.token)
  return url.href
}
export async function revokeFeed(ctx: TemplateContext, row: Subscription) {
  if (row.revoked_at) throw new Error('denied')
  z.literal(true).parse(
    await courseRpc(ctx, 'revoke_calendar_subscription', { p_id: row.id, p_expected_version: row.version }),
  )
}
export type Cursor = { at: string; id: string }
export type EventContext = TemplateContext & { permissions: readonly string[] }
function manage(ctx: EventContext) {
  if (!ctx.permissions.includes('courses.manage')) throw new Error('denied')
}
export async function managedEvents(
  ctx: EventContext,
  from: Date,
  to: Date,
  search: string,
  before?: Cursor,
) {
  manage(ctx)
  const page = globalEventsPageSchema.parse(
    await courseRpc(ctx, 'global_calendar_events', {
      p_from: from.toISOString(),
      p_to: to.toISOString(),
      p_manage: true,
      p_search: search.trim(),
      p_limit: 50,
      p_before_at: before?.at ?? null,
      p_before_id: before?.id ?? null,
    }),
  )
  const last = page.items.at(-1)
  if (
    page.has_more &&
    (!last ||
      page.next_cursor.id !== last.id ||
      page.next_cursor.at !== last.updated_at ||
      before?.id === last.id)
  )
    throw new Error('invalid_cursor')
  return page
}
export function eventForm(day: string, zone: string, row?: GlobalEvent) {
  const timeZone = row?.time_zone ?? zone
  const time = (stamp: string) => {
    const ms =
      parseIsoOffsetEpochMs(stamp) ?? (/[zZ]|[+-]\d{2}:\d{2}$/.test(stamp) ? Number.NaN : Date.parse(stamp))
    if (!Number.isFinite(ms) || !validZone(timeZone)) return ''
    const parts = getDateTimeFormatter('en-US', {
      timeZone,
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    }).formatToParts(ms)
    let year = ''
    let month = ''
    let dayPart = ''
    let hour = ''
    let minute = ''
    for (const part of parts) {
      if (part.type === 'year') year = part.value
      else if (part.type === 'month') month = part.value
      else if (part.type === 'day') dayPart = part.value
      else if (part.type === 'hour') hour = part.value
      else if (part.type === 'minute') minute = part.value
    }
    return `${year}-${month}-${dayPart}T${hour === '24' ? '00' : hour}:${minute}`
  }
  return {
    title: row?.title ?? '',
    description: row?.description ?? '',
    link_url: row?.link_url ?? '',
    time_zone: timeZone,
    starts_at: row ? time(row.starts_at) : day + 'T09:00',
    ends_at: row ? time(row.ends_at) : day + 'T10:00',
  }
}
export type EventForm = ReturnType<typeof eventForm>
export type EventAction = 'save' | 'publish' | 'unpublish' | 'archive' | 'recover'
export function eventPayload(form: EventForm, row?: GlobalEvent) {
  const fields = z
    .object({
      title: z.string().trim().min(1).max(200),
      description: z.string().max(8000),
      link_url: z.string().trim().refine(validEventLink),
      time_zone: z.string().refine(validZone),
      starts_at: z.string(),
      ends_at: z.string(),
    })
    .parse(form)
  const window = resolveScheduleWindow(fields, row)
  if (!window) throw new Error('invalid_time')
  return { ...fields, ...window }
}
export async function changeEvent(
  ctx: EventContext,
  row: GlobalEvent | undefined,
  action: EventAction,
  key: string,
  form?: EventForm,
) {
  manage(ctx)
  if (
    (!row && action !== 'save') ||
    (row &&
      (!!row.archived_at !== (action === 'recover') ||
        (action === 'publish' && row.published) ||
        (action === 'unpublish' && !row.published)))
  )
    throw new Error('denied')
  const data = globalEventSchema.parse(
    await courseRpc(ctx, 'manage_global_event', {
      p_id: row?.id ?? null,
      p_action: action,
      p_expected_version: row?.version ?? 0,
      p_request_id: z.uuid().parse(key),
      p_payload: action === 'save' ? eventPayload(form!, row) : {},
    }),
  )
  if ((row && data.id !== row.id) || data.version !== (row?.version ?? 0) + 1) throw new Error('unconfirmed')
  return data
}
export type Invitation = z.infer<typeof ownCalendarInvitations>['items'][number]
export type Reply = z.infer<typeof calendarResponse>
export async function invitations(ctx: TemplateContext, after?: Cursor, direct?: string) {
  const page = ownCalendarInvitations.parse(
    await courseRpc(
      ctx,
      'calendar_invitations',
      direct
        ? { p_event_id: z.uuid().parse(direct) }
        : after
          ? { p_after_at: after.at, p_after_id: after.id }
          : {},
    ),
  )
  if (
    direct &&
    (page.next_cursor || page.items.length > 1 || page.items.some((item) => item.event_id !== direct))
  )
    throw new Error('denied')
  if (page.next_cursor && (!page.items.length || page.next_cursor.id === after?.id))
    throw new Error('invalid_cursor')
  return page
}
export async function respond(ctx: TemplateContext, row: Invitation, response: Reply) {
  z.literal(true).parse(
    await courseRpc(ctx, 'reply_calendar_invitation', {
      p_event_id: row.event_id,
      p_event_version: row.event_version,
      p_expected_revision: row.revision,
      p_response: calendarResponse.parse(response),
    }),
  )
}
function eventRef(ctx: EventContext, row: GlobalEvent) {
  manage(ctx)
  if (!row.published || row.archived_at || Date.parse(row.ends_at) <= Date.now()) throw new Error('denied')
  return { p_event_id: row.id, p_event_version: row.version }
}
export async function recipients(ctx: EventContext, row: GlobalEvent, search: string) {
  const args = eventRef(ctx, row)
  const roster = calendarInvitationRoster.parse(await courseRpc(ctx, 'calendar_invitations', args))
  const found =
    search.trim().length < 2
      ? []
      : calendarInvitationRecipients.parse(
          await courseRpc(ctx, 'calendar_invitation_recipients', { ...args, p_search: search.trim() }),
        )
  return { roster, found: found.filter((item) => !roster.some((r) => r.user_code === item.user_code)) }
}
export async function invite(
  ctx: EventContext,
  row: GlobalEvent,
  recipient: { user_code: string; revision: number },
  enabled: boolean,
) {
  z.literal(true).parse(
    await courseRpc(ctx, 'set_calendar_invitation', {
      ...eventRef(ctx, row),
      p_user_code: recipient.user_code,
      p_expected_revision: recipient.revision,
      p_invited: enabled,
    }),
  )
}
