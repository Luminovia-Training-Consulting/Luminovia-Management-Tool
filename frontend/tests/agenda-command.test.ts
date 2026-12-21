import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import {
  appointmentDraft,
  appointmentOperation,
  saveAppointment,
  meetingHref,
  appointmentFailure,
} from '../app/lib/agenda-command'
import { calendarDate, dayKey, filterAgenda, runCalendar, type Appointment } from '../app/lib/agenda'

const actor = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const id = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const request = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const expected = { user: { id: actor }, access_token: 'local-fixture' } as Session
const day = new Date(2026, 1, 16)
const item: Appointment = {
  id,
  title: 'Vorbereitung',
  description: 'Kapitel 2',
  start: '2026-02-16T08:30:25.123Z',
  end: '2026-02-16T10:00:25.123Z',
  personal: { owner: actor, version: 4, meeting: '' },
}
const draft = appointmentDraft(day, item)
const operation = appointmentOperation(actor, { ...draft, title: 'Kursplanung' }, item)
const signal = new AbortController().signal
function fixture(data: unknown) {
  const getSession = vi.fn().mockResolvedValue({ data: { session: expected } })
  const abortSignal = vi.fn().mockResolvedValue({ data })
  const setHeader = vi.fn(() => ({ abortSignal }))
  const rpc = vi.fn(() => ({ setHeader }))
  return { client: { auth: { getSession }, rpc } as unknown as SupabaseClient, getSession, rpc, setHeader }
}
it('deep-links to the viewer’s local date and filters one course without fetching any other records', () => {
  const start = new Date(2026, 3, 7, 0, 15)
  expect(runCalendar(id, start.toISOString())).toEqual({
    path: '/calendar',
    query: { day: '2026-04-07', scope: 'courses', run: id },
  })
  expect(calendarDate('2026-02-30')).toBeUndefined()
  expect(calendarDate(['2026-10-25'])).toBeUndefined()
  expect(dayKey(calendarDate('2026-10-25')!)).toBe('2026-10-25')
  const row = { ...item, run: id, context: 'CBW · Beispiel', topics: ['Grundlagen'] }
  expect(filterAgenda([row, { ...row, run: actor }], 'beispiel grund', id)).toEqual([row])
})
it('creates explicit local intervals and only updates changed fields, preserving sub-minute precision', () => {
  const create = appointmentOperation(actor, { ...appointmentDraft(day), title: ' Beratung ' })
  expect(create).toMatchObject({
    action: 'create',
    values: {
      title: 'Beratung',
      starts_at: new Date(2026, 1, 16, 9).toISOString(),
      ends_at: new Date(2026, 1, 16, 10).toISOString(),
    },
  })
  expect(operation).toEqual({ action: 'update', id, expected_version: 4, values: { title: 'Kursplanung' } })
  expect(appointmentOperation(actor, draft, item, true)).toEqual({
    action: 'delete',
    id,
    expected_version: 4,
  })
  expect(() => appointmentOperation(actor, { ...draft, end: draft.start }, item)).toThrow('invalid_time')
  expect(() => appointmentOperation(actor, draft, item)).toThrow('unchanged')
})
it('never targets shared events, other accounts, assignments or unversioned appointments', () => {
  for (const bad of [
    { ...item, published: true },
    { ...item, job: id },
    { ...item, run: id },
    { ...item, personal: undefined },
    { ...item, personal: { owner: id, version: 4, meeting: '' } },
  ]) {
    expect(() => appointmentOperation(actor, draft, bad, true)).toThrow('not_editable')
  }
})
it('only renders valid HTTPS meeting destinations', () => {
  expect(meetingHref('https://meet.example.org/raum')).toBe('https://meet.example.org/raum')
  for (const unsafe of [
    'javascript:alert(1)',
    'http://example.org',
    'https://a@example.org',
    'https://example.org:0',
    'https://example.org/a b',
  ])
    expect(meetingHref(unsafe)).toBeUndefined()
})
it('pins the actor and exact request to the Rust command and rechecks the session', async () => {
  const { client, getSession, rpc, setHeader } = fixture({
    scope: 'personal',
    results: [{ action: 'update', id, version: 5 }],
  })
  await saveAppointment(client, expected, operation, request, signal)
  expect(getSession).toHaveBeenCalledTimes(2)
  expect(rpc).toHaveBeenCalledWith('apply_json_calendar_commands', {
    p_request_id: request,
    p_payload: {
      format: 'luminovia.calendar.commands',
      scope: 'personal',
      version: 1,
      operations: [operation],
    },
  })
  expect(setHeader).toHaveBeenCalledWith('Authorization', 'Bearer local-fixture')
})
it('refuses stale sessions, aborted work and unrelated receipts', async () => {
  const { client, getSession, rpc } = fixture(null)
  getSession.mockResolvedValueOnce({ data: { session: null } })
  await expect(saveAppointment(client, expected, operation, request, signal)).rejects.toThrow(
    'session_changed',
  )
  await expect(saveAppointment(client, expected, operation, request, AbortSignal.abort())).rejects.toThrow()
  expect(rpc).not.toHaveBeenCalled()
  for (const result of [
    { id: actor, version: 5, action: 'update' },
    { id, action: 'delete' },
    { id, action: 'update' },
  ]) {
    const bad = fixture({ scope: 'personal', results: [result] })
    await expect(saveAppointment(bad.client, expected, operation, request, signal)).rejects.toThrow(
      'unconfirmed',
    )
  }
  expect(appointmentFailure({ code: 'PT409', message: 'private' })).toContain('aktualisieren')
})
