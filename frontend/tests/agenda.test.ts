import { expect, it, vi } from 'vitest'
import type { SupabaseClient } from '@supabase/supabase-js'
import { windowRows, localDay, courseRows, eventRows, assignmentRows } from '../app/lib/agenda'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const start = new Date('2026-03-29T12:00:00Z')
const row = {
  id: actor,
  user_id: actor,
  title: 'Termin',
  description: '',
  starts_at: start.toISOString(),
  ends_at: '2026-03-29T13:00:00Z',
}
const read = (rpc: unknown) =>
  windowRows(
    { rpc } as SupabaseClient,
    actor,
    'personal',
    start,
    localDay(start, 1),
    new AbortController().signal,
  )
const response = (items: unknown[], has_more = false) => ({
  abortSignal: async () => ({ data: { items, has_more } }),
})
it('uses local calendar days at daylight transitions', () => {
  expect(localDay(start, 1).getHours()).toBe(0)
  expect(localDay(start, 1).getDate()).toBe(30)
})
it('passes stable cursors and does not repeat rows', async () => {
  const rpc = vi
    .fn()
    .mockReturnValueOnce(response([row], true))
    .mockReturnValue(response([]))
  expect(await read(rpc)).toHaveLength(1)
  expect(rpc.mock.calls[1]?.[1]).toMatchObject({
    p_actor: actor,
    p_after_at: row.starts_at,
    p_after_id: row.id,
  })
})
it('rejects actor mismatches, duplicates and stalled cursors', async () => {
  await expect(
    read(() => response([{ ...row, user_id: 'f0b22d52-44fb-4385-8e06-da7510b78647' }])),
  ).rejects.toThrow()
  await expect(read(() => response([row], true))).rejects.toThrow()
  await expect(read(() => response([], true))).rejects.toThrow()
})

const run = 'f0b22d52-44fb-4385-8e06-da7510b78647'
const course = { id: run, course_templates: null, course_sessions: [row] }
const end = localDay(start, 1)
const signal = new AbortController().signal
const page = (data: unknown) => ({ abortSignal: async () => ({ data }) })
const client = (rpc: unknown) => ({ rpc }) as SupabaseClient

it('pages visible courses by run, preserving separate session and run IDs even for hidden templates', async () => {
  const rpc = vi
    .fn()
    .mockReturnValueOnce(page({ items: [course], next_after: run }))
    .mockReturnValue(
      page({
        items: [
          {
            ...course,
            id: actor,
            course_templates: { title: 'Kurs A' },
            course_sessions: [{ ...row, id: run }],
          },
        ],
        next_after: null,
      }),
    )
  const rows = await courseRows(client(rpc), start, end, signal)
  expect(rows).toMatchObject([
    { id: 'course-' + actor, title: 'Kurstermin', run },
    { title: 'Kurs A', run: actor },
  ])
  expect(rpc).toHaveBeenLastCalledWith('calendar_course_runs', {
    p_after_id: run,
    p_from: start.toISOString(),
    p_to: end.toISOString(),
  })
})
it('rejects repeated runs and aborted requests', async () => {
  const rpc = vi.fn().mockReturnValue(page({ items: [course], next_after: run }))
  await expect(courseRows(client(rpc), start, end, signal)).rejects.toThrow('Duplicate')
  await expect(courseRows(client(rpc), start, end, AbortSignal.abort())).rejects.toThrow()
  expect(rpc).toHaveBeenCalledTimes(2)
})

it('projects only the supplied calendar relations and omits hidden topics and duplicate lecturer labels', async () => {
  const rich = {
    ...course,
    organisations: { name: 'Beispiel GmbH' },
    lecturers: [{ display_name: 'A' }, { display_name: 'A' }],
    course_templates: {
      title: 'Einführung',
      course_template_topics: [{ topics: null }, { topics: { label_de: 'Daten', label_en: 'Data' } }],
    },
  }
  const rpc = vi.fn().mockReturnValue(page({ items: [rich], next_after: null }))
  expect(await courseRows(client(rpc), start, end, signal)).toMatchObject([
    { title: 'Einführung', context: 'Beispiel GmbH · A', topics: ['Daten'] },
  ])
  expect(rpc).toHaveBeenCalledTimes(1)
})
it('only reads published events with the updated_at cursor, never draft or archived events', async () => {
  const event = { ...row, updated_at: row.ends_at, published: true, archived_at: null }
  const rpc = vi
    .fn()
    .mockReturnValueOnce(
      page({ items: [event], has_more: true, next_cursor: { at: event.updated_at, id: actor } }),
    )
    .mockReturnValue(page({ items: [], has_more: false, next_cursor: null }))
  expect(await eventRows(client(rpc), start, end, signal)).toMatchObject([
    { published: true, title: row.title },
  ])
  expect(rpc).toHaveBeenLastCalledWith(
    'global_calendar_events',
    expect.objectContaining({ p_manage: false, p_before_at: event.updated_at, p_before_id: actor }),
  )
  for (const change of [{ published: false }, { archived_at: row.ends_at }]) {
    const invalid = client(() =>
      page({ items: [{ ...event, ...change }], has_more: false, next_cursor: null }),
    )
    await expect(eventRows(invalid, start, end, signal)).rejects.toThrow()
  }
})
it('loads assignment metadata once per job and keeps assignments when metadata is unavailable', async () => {
  const assignment = { ...row, job_claims: { job_id: actor } }
  const rpc = vi
    .fn()
    .mockReturnValueOnce(response([assignment, { ...assignment, id: run }]))
    .mockReturnValueOnce(page([{ id: actor, title: 'Schulung', course_run_id: run }]))
  expect(await assignmentRows(client(rpc), actor, start, end, signal)).toMatchObject([
    { title: 'Schulung', run, job: actor },
    { run },
  ])
  expect(rpc).toHaveBeenLastCalledWith('assignment_calendar_metadata', { p_job_ids: [actor] })
  rpc
    .mockReturnValueOnce(response([assignment]))
    .mockReturnValueOnce({ abortSignal: async () => ({ error: { code: '42501' } }) })
  expect(await assignmentRows(client(rpc), actor, start, end, signal)).toMatchObject([
    { job: actor, title: 'Bestätigter Auftrag' },
  ])
})

it('retries a busy course window read and surfaces other failures immediately', async () => {
  const busy = { abortSignal: async () => ({ data: null, error: { code: 'finance_busy' }, status: 503 }) }
  const rpc = vi
    .fn()
    .mockReturnValueOnce(busy)
    .mockReturnValue(page({ items: [course], next_after: null }))
  expect(await courseRows(client(rpc), start, end, signal)).toHaveLength(1)
  expect(rpc).toHaveBeenCalledTimes(2)
  const broken = {
    abortSignal: async () => ({ data: null, error: { code: '57014' }, status: 500 }),
  }
  const failing = vi.fn().mockReturnValue(broken)
  await expect(courseRows(client(failing), start, end, signal)).rejects.toMatchObject({ code: '57014' })
  expect(failing).toHaveBeenCalledTimes(1)
})

it('uses inline job_claims title and course_run_id without extra metadata call and deduplicates identical job slots', async () => {
  const { deduplicateAgendaRows } = await import('../app/lib/agenda')
  const inlineAssignment = {
    ...row,
    job_claims: { job_id: actor, title: 'Direktkurs', course_run_id: run },
  }
  const rpc = vi.fn().mockReturnValueOnce(response([inlineAssignment, { ...inlineAssignment, id: run }]))
  const rows = await assignmentRows(client(rpc), actor, start, end, signal)
  expect(rpc).toHaveBeenCalledTimes(1)
  expect(rows[0]).toMatchObject({ title: 'Direktkurs', job: actor, run })
  expect(deduplicateAgendaRows(rows)).toHaveLength(1)
  expect(deduplicateAgendaRows(rows)[0]).toMatchObject({ title: 'Direktkurs', job: actor, run })
})
