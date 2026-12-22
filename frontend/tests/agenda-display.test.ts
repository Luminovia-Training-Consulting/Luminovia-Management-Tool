import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import { monthDays, monthlyAppointments, accent, saveColors, tone } from '../app/lib/agenda-display'
import { seriesPreview, seriesDefaults, cancelSeries, saveSeries } from '../app/lib/agenda-series'
import { appointmentDraft } from '../app/lib/agenda-command'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const id = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const event = {
  id,
  start: '2032-02-26T23:00:00Z',
  end: '2032-02-28T23:00:00Z',
  title: 'Kurs',
  description: '',
  personal: { owner: actor, series: id, meeting: '' },
}
function fixture(data: unknown) {
  const session = { user: { id: actor }, access_token: 'fixture' } as Session
  const rpc = vi.fn().mockReturnValue({ setHeader: () => ({ abortSignal: async () => ({ data }) }) })
  const ctx = {
    client: { auth: { getSession: async () => ({ data: { session } }) }, rpc } as unknown as SupabaseClient,
    signal: new AbortController().signal,
    session,
  }
  return { ctx, rpc }
}
it('segments leap-month appointments at local midnight without an extra end day', () => {
  const days = monthDays('2032-02')
  expect(days).toHaveLength(29)
  const rows = monthlyAppointments(days, 'Europe/Berlin', [event])
  const active = [...rows].filter(([, items]) => items.length).map(([key]) => key)
  expect(active).toEqual(['2032-02-27', '2032-02-28'])
})
it('uses the darker default until a preference is explicitly saved', async () => {
  const palette = {
    version: 0,
    personal_event_color: '#E1EDDA',
    assignment_event_color: '#FFF0C5',
    customer_event_color: '#DFE6EA',
  } as const
  const { ctx, rpc } = fixture({ ...palette, version: 1 })
  expect(accent(event, palette)).toBe('border-calendar')
  const saved = await saveColors(ctx, palette)
  expect(accent(event, saved)).toBe('border-calendar-mint')
  expect(accent({ ...event, customer: true }, saved)).toBe('border-calendar-slate')
  expect(rpc.mock.calls[0]![1].p_expected_version).toBe(0)
})
it('previews recurrence in wall time and saves only the exact reviewed count', async () => {
  const item = {
    ...appointmentDraft(new Date()),
    title: 'Termin',
    start: '2032-03-26T09:00',
    end: '2032-03-26T10:00',
  }
  const rule = { ...seriesDefaults(), frequency: 'weekly' as const, count: '2' }
  const data = seriesPreview(item, rule, 'Europe/Berlin')
  expect(data.p_occurrences.map((slot) => slot.starts_at)).toEqual([
    '2032-03-26T08:00:00.000Z',
    '2032-04-02T07:00:00.000Z',
  ])
  expect(() => seriesPreview(item, { ...rule, count: '53' }, 'Europe/Berlin')).toThrow()
  const { ctx, rpc } = fixture({ series_id: id, created: 1 })
  await expect(saveSeries(ctx, data, actor)).rejects.toThrow('unconfirmed')
  expect(rpc).toHaveBeenCalledWith('create_my_personal_event_series', { ...data, p_request_id: actor })
})
it('restricts cancellation to the owner of the selected personal series', async () => {
  const { ctx, rpc } = fixture(4)
  await expect(cancelSeries(ctx, { ...event, personal: { ...event.personal, owner: id } })).rejects.toThrow(
    'denied',
  )
  expect(rpc).not.toHaveBeenCalled()
  expect(await cancelSeries(ctx, event)).toBe(4)
  expect(rpc).toHaveBeenCalledWith('cancel_my_future_personal_events', { p_series_id: id })
})
it('gives each course a stable calendar colour and distinct category defaults', () => {
  const course = { ...event, personal: undefined, published: true, run: id }
  expect(tone(course)).toBe(tone({ ...course, id: actor }))
  expect(tone({ ...event, personal: undefined, job: id })).toBe('peach')
  expect(tone(event)).toBe('blue')
})
