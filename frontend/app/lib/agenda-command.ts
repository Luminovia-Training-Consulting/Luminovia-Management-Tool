import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { validZone, zonedInstant } from '../../shared/courses/dates'
import { dayKey, type Appointment } from './agenda'
import { getDateTimeFormatter } from './format-cache'
import { assertCurrent } from './portal-setup'

export function meetingHref(raw: string) {
  if (
    raw.length > 2000 ||
    !/^https:\/\/[a-zA-Z0-9](?:[a-zA-Z0-9.-]*[a-zA-Z0-9])?(?::\d{1,5})?(?:[/?#][^\s<>"\\]*)?$/.test(raw)
  )
    return
  try {
    const url = new URL(raw)
    if (!url.username && !url.password && url.port !== '0') return url.href
  } catch {
    return undefined
  }
  return undefined
}
export function localMinute(date: Date, timeZone?: string): string {
  if (timeZone !== undefined) {
    if (!Number.isFinite(date.getTime())) return ''
    const zone = timeZone && validZone(timeZone) ? timeZone : 'UTC'
    const parts = getDateTimeFormatter('en-US', {
      timeZone: zone,
      calendar: 'iso8601',
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    }).formatToParts(date)
    let year = ''
    let month = ''
    let day = ''
    let hour = ''
    let minute = ''
    for (const part of parts) {
      if (part.type === 'year') year = part.value
      else if (part.type === 'month') month = part.value
      else if (part.type === 'day') day = part.value
      else if (part.type === 'hour') hour = part.value === '24' ? '00' : part.value
      else if (part.type === 'minute') minute = part.value
    }
    return `${year.padStart(4, '0')}-${month}-${day}T${hour}:${minute}`
  }
  return (
    dayKey(date) +
    'T' +
    String(date.getHours()).padStart(2, '0') +
    ':' +
    String(date.getMinutes()).padStart(2, '0')
  )
}
export function instant(input: string, timeZone?: string): string {
  const zone = timeZone !== undefined ? timeZone : Intl.DateTimeFormat().resolvedOptions().timeZone
  const iso = zonedInstant(input, zone)
  if (!iso) throw new Error('invalid_time')
  return iso
}

export function appointmentDraft(day: Date, item?: Appointment, timeZone?: string) {
  const zone = timeZone !== undefined ? (timeZone && validZone(timeZone) ? timeZone : 'UTC') : undefined
  return {
    title: item?.title ?? '',
    description: item?.description ?? '',
    meeting: item?.personal?.meeting ?? '',
    start: item ? localMinute(new Date(item.start), zone) : dayKey(day) + 'T09:00',
    end: item ? localMinute(new Date(item.end), zone) : dayKey(day) + 'T10:00',
  }
}
export type AppointmentDraft = ReturnType<typeof appointmentDraft>

export function appointmentOperation(
  actor: string,
  draft: AppointmentDraft,
  item?: Appointment,
  remove = false,
  timeZone?: string,
) {
  if (
    item &&
    (!item.personal?.version || item.personal.owner !== actor || item.job || item.run || item.published)
  )
    throw new Error('not_editable')
  const target = item && {
    id: z.uuid().parse(item.id),
    expected_version: z.number().int().positive().parse(item.personal?.version),
  }
  if (remove) {
    if (!target) throw new Error('not_editable')
    return { action: 'delete' as const, ...target }
  }
  const title = draft.title.trim()
  const meeting = draft.meeting.trim()
  if (!title || title.length > 200 || draft.description.length > 10000 || (meeting && !meetingHref(meeting)))
    throw new Error('invalid_fields')
  if (timeZone !== undefined && !validZone(timeZone)) throw new Error('invalid_time')
  const zone = timeZone ?? Intl.DateTimeFormat().resolvedOptions().timeZone
  if (!validZone(zone)) throw new Error('invalid_time')
  const changed =
    !item ||
    draft.start !== localMinute(new Date(item.start), zone) ||
    draft.end !== localMinute(new Date(item.end), zone)
  const schedule = changed
    ? {
        starts_at: instant(draft.start, zone),
        ends_at: instant(draft.end, zone),
        time_zone: zone,
      }
    : undefined
  if (schedule && Date.parse(schedule.starts_at) >= Date.parse(schedule.ends_at))
    throw new Error('invalid_time')
  const values = {
    ...(title !== item?.title && { title }),
    ...(draft.description !== item?.description && { description: draft.description }),
    ...(meeting !== item?.personal?.meeting && { meeting_url: meeting }),
    ...schedule,
  }
  if (!Object.keys(values).length) throw new Error('unchanged')
  return target ? { action: 'update' as const, ...target, values } : { action: 'create' as const, values }
}

const receipt = z.object({
  scope: z.literal('personal'),
  results: z.tuple([
    z.object({ action: z.string(), id: z.uuid(), version: z.number().int().positive().nullish() }),
  ]),
})
export type AppointmentOperation = ReturnType<typeof appointmentOperation>
export async function saveAppointment(
  client: SupabaseClient,
  session: Session,
  operation: AppointmentOperation,
  requestId: string,
  signal: AbortSignal,
) {
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('apply_json_calendar_commands', {
      p_request_id: z.uuid().parse(requestId),
      p_payload: {
        format: 'luminovia.calendar.commands',
        scope: 'personal',
        version: 1,
        operations: [operation],
      },
    })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const [result] = receipt.parse(data).results
  if (
    result.action !== operation.action ||
    ('id' in operation && result.id !== operation.id) ||
    (operation.action !== 'delete' && !result.version)
  )
    throw new Error('unconfirmed')
}

export function appointmentFailure(error: unknown) {
  const code = error && typeof error === 'object' && 'code' in error ? error.code : undefined
  if (['40001', 'PT409', 'revision_conflict', '23P01'].includes(String(code)))
    return 'Termin geändert oder Zeitraum belegt. Bitte den Kalender aktualisieren und die Zeiten prüfen.'
  if (code === '42501' || code === 'PT403') return 'Keine Berechtigung für diesen Termin.'
  if (error instanceof Error) {
    if (error.message === 'session_changed')
      return 'Die Sitzung hat sich geändert. Bitte den Kalender neu öffnen.'
    if (error.message === 'invalid_time')
      return 'Bitte eine eindeutige Ortszeit wählen. Das Ende muss nach dem Beginn liegen.'
    if (error.message === 'invalid_fields') return 'Bitte Titel, Beschreibung und HTTPS-Link prüfen.'
    if (error.message === 'unchanged') return 'Es gibt keine Änderungen.'
  }
  return 'Speichern nicht bestätigt. Bitte mit denselben Angaben erneut versuchen.'
}
