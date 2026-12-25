import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import {
  agendaRange,
  changeEvent,
  eventForm,
  eventPayload,
  exportCalendar,
  importCalendar,
  invite,
  respond,
  rotateFeed,
  subscriptionKey,
  type EventContext,
} from '../app/lib/agenda-tools'
import { parseCalendarImport } from '../shared/calendar/import-ical'
import { calendarFile } from '../shared/calendar/ical'
import { calendarExportSchema } from '../shared/calendar/schema'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const request = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const time_zone = 'Europe/Berlin'
const starts_at = '2032-04-04T10:00:00Z',
  ends_at = '2032-04-04T12:00:00Z'
const event = {
  id: actor,
  title: 'Frühjahr',
  description: 'Veranstaltung',
  starts_at,
  ends_at,
  link_url: '',
  time_zone,
  archived_at: null,
  updated_at: starts_at,
  published: true,
  version: 3,
}
function fixture(data: unknown) {
  const session = { user: { id: actor }, access_token: 'fixture' } as Session
  const rpc = vi.fn().mockReturnValue({ setHeader: () => ({ abortSignal: async () => ({ data }) }) })
  const ctx: EventContext = {
    client: { auth: { getSession: async () => ({ data: { session } }) }, rpc } as unknown as SupabaseClient,
    signal: new AbortController().signal,
    session,
    permissions: ['courses.manage'],
  }
  return { ctx, rpc }
}
it('pins displayed day boundaries across DST without changing unchanged instants', () => {
  const { start, end } = agendaRange('2026-03-29', '2026-03-29', time_zone)
  expect(+end - +start).toBe(23 * 3600000)
  const fields = eventForm('', time_zone, event)
  expect(eventPayload(fields, event)).toMatchObject({ starts_at, ends_at })
  expect(() => eventPayload({ ...fields, link_url: 'https://user:pass@example.com' })).toThrow()
  expect(() => eventPayload({ ...fields, starts_at: '2026-10-25T02:30' })).toThrow('invalid_time')
})
it('refuses private content in assignment-only exports and restricts civil range', async () => {
  const { ctx, rpc } = fixture([{ ...event, kind: 'private' }])
  await expect(exportCalendar(ctx, '2032-04-01', '2032-05-01', time_zone, true)).rejects.toThrow(
    'invalid_window',
  )
  expect(rpc).not.toHaveBeenCalled()
  await expect(exportCalendar(ctx, '2032-04-01', '2032-04-30', time_zone, false)).rejects.toThrow('denied')
  const file = await exportCalendar(ctx, '2032-04-01', '2032-04-30', time_zone, true)
  expect(file).toContain('CLASS:PRIVATE')
  expect(file).not.toContain('Veranstaltung')
  const p_events = parseCalendarImport(file, time_zone, '2032-04-01', '2032-04-30', 'Termin')
  expect(p_events[0]?.title).toBe(event.title)
  const write = fixture({ created: 1, skipped: 0 })
  await importCalendar(write.ctx, { p_events })
  expect(write.rpc).toHaveBeenCalledWith('import_my_calendar', { p_events })
  await expect(importCalendar(write.ctx, { p_events: p_events.concat(p_events) })).rejects.toThrow()
  expect(write.rpc).toHaveBeenCalledOnce()
})
it('only enables valid management transitions with the exact version', async () => {
  const { ctx, rpc } = fixture({ ...event, published: false, version: 4 })
  await expect(changeEvent({ ...ctx, permissions: [] }, event, 'archive', request)).rejects.toThrow('denied')
  await expect(changeEvent(ctx, event, 'publish', request)).rejects.toThrow('denied')
  await changeEvent(ctx, event, 'unpublish', request)
  expect(rpc).toHaveBeenCalledOnce()
  expect(rpc).toHaveBeenCalledWith('manage_global_event', {
    p_id: actor,
    p_action: 'unpublish',
    p_expected_version: 3,
    p_request_id: request,
    p_payload: {},
  })
})
it('pins invitations and answers to their own reviewed event and response versions', async () => {
  const { ctx, rpc } = fixture(true)
  const recipient = { user_code: 'LV-1234-ABCD-EF01-2345-6789', revision: 5 }
  await expect(invite(ctx, { ...event, published: false }, recipient, true)).rejects.toThrow('denied')
  await invite(ctx, event, recipient, true)
  expect(rpc).toHaveBeenCalledWith('set_calendar_invitation', {
    p_event_id: actor,
    p_event_version: 3,
    p_expected_revision: 5,
    p_user_code: recipient.user_code,
    p_invited: true,
  })
  await respond(
    ctx,
    { ...event, event_id: actor, event_version: 3, revision: 7, response: 'pending' },
    'tentative',
  )
  expect(rpc).toHaveBeenCalledWith('reply_calendar_invitation', {
    p_event_id: actor,
    p_event_version: 3,
    p_expected_revision: 7,
    p_response: 'tentative',
  })
})
it('reveals only confirmed subscription addresses on a trusted transport', async () => {
  const { ctx, rpc } = fixture({
    id: actor,
    label: 'Kalender',
    version: 1,
    expires_at: ends_at,
    created_at: starts_at,
    revoked_at: null,
    include_private: false,
  })
  const key = subscriptionKey()
  await expect(rotateFeed(ctx, 'http://example.invalid', undefined, 'Kalender', false, key)).rejects.toThrow(
    'denied',
  )
  expect(rpc).not.toHaveBeenCalled()
  const url = await rotateFeed(ctx, 'https://example.invalid/backend', undefined, 'Kalender', false, key)
  expect(new URL(url).pathname).toBe('/backend/functions/v1/calendar-feed')
  expect(new URL(url).searchParams.has('token')).toBe(true)
  await expect(rotateFeed(ctx, 'https://example.invalid', undefined, 'Kalender', true, key)).rejects.toThrow(
    'unconfirmed',
  )
})

it('allows client-side calendarFile exports above 500 events while keeping RPC export schema capped at 500', () => {
  const events = Array.from({ length: 505 }, (_, index) => ({
    id: `${String(index + 1).padStart(8, '0')}-1111-4111-8111-111111111111`,
    kind: (index % 2 === 0 ? 'private' : 'assignment') as 'private' | 'assignment',
    title: `Termin ${index + 1}`,
    starts_at,
    ends_at,
    time_zone,
  }))
  expect(calendarExportSchema.safeParse(events).success).toBe(false)
  const ics = calendarFile(events, 'Viele Termine')
  expect(ics.match(/BEGIN:VEVENT/g)?.length).toBe(505)
})
