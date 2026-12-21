import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import {
  confirmation,
  drafts,
  draftWriter,
  freshSnapshot,
  manageDraft,
  type CreatorContext,
  type Draft,
} from '../app/lib/course-creator'
import { draftPayload, publish, assign } from '../app/lib/academy-courses'
import type { CourseWorkspace } from '../app/lib/course-workspace'
const target = '80c3c863-458b-44c5-918e-bcb6cd6b7b3a'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const org = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const request = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const options = { organisations: [{ id: org, name: 'Beispiel' }], templates: [] }
const draft = freshSnapshot()
draft.content.title = 'Beispiel'
draft.run.organisation_id = org
draft.run.time_zone = 'Europe/Berlin'
draft.run.sessions = [{ starts_at: '2030-07-08T10:00', ends_at: '2030-07-08T12:00' }]
const editing: Draft = {
  id: target,
  state: 'editing',
  title: draft.content.title,
  payload: draft,
  revision: 1,
  course_run_id: null,
  next_action: null,
  updated_at: '2025-01-03T11:00:00Z',
  from_enquiry: true,
}
function fixture(...responses: unknown[]) {
  const session = { user: { id: actor }, access_token: 'fixture' } as Session
  const rpc = vi.fn().mockImplementation(() => ({
    setHeader: () => ({
      abortSignal: async () => {
        const data = responses.shift()
        if (data instanceof Error) throw data
        return { data }
      },
    }),
  }))
  const ctx: CreatorContext = {
    client: { auth: { getSession: async () => ({ data: { session } }) }, rpc } as unknown as SupabaseClient,
    signal: new AbortController().signal,
    session,
    permissions: ['courses.manage'],
    flags: { edition: 'internal', academy: false, writable: true, lms: true },
  }
  return { ctx, rpc }
}
it('pins the enquiry company and rejects mismatched editor data or duplicate requests', async () => {
  const { ctx, rpc } = fixture([editing])
  await expect(drafts(ctx, actor)).rejects.toThrow('denied')
  await expect(manageDraft(ctx, editing, request)).rejects.toThrow('denied')
  const foreign = structuredClone(draft)
  foreign.run.organisation_id = actor
  await expect(draftWriter(ctx, target, editing)(foreign)).rejects.toThrow('denied')
  expect(() => confirmation(foreign, options, false, editing)).toThrow('organisation')
  expect(rpc).toHaveBeenCalledOnce()
})
it('queues exact typed snapshots and confirms the latest acknowledged revision only', async () => {
  const { ctx, rpc } = fixture(
    editing,
    { ...editing, revision: 2 },
    { ...editing, revision: 3, payload: null, state: 'created', course_run_id: request },
  )
  const write = draftWriter(ctx, target)
  const data = structuredClone(draft)
  const pending = write(data)
  data.content.title = 'Neu'
  const created = write(data, options)
  await pending
  await expect(created).resolves.toBe(request)
  expect(rpc.mock.calls.map((call) => call[1].p_expected_revision)).toEqual([0, 1, 2])
  expect(rpc.mock.calls[0]![1].p_payload.content.title).toBe('Beispiel')
  expect(rpc.mock.calls[2]![1]).toMatchObject({
    p_action: 'create_course',
    p_payload: {
      next_action: 'course',
      run: { organisation_id: org, sessions: [{ starts_at: '2030-07-08T08:00:00.000Z' }] },
      content: { title: 'Neu' },
    },
  })
  await expect(write(data)).rejects.toThrow('denied')
})
it('replays an ambiguous save unchanged before new edits', async () => {
  const { ctx, rpc } = fixture(new Error('timeout'), editing, { ...editing, revision: 2 })
  const write = draftWriter(ctx, target)
  await expect(write(draft)).rejects.toThrow('timeout')
  await write({ ...draft, content: { ...draft.content, title: 'Weiter' } })
  expect(rpc.mock.calls[0]).toEqual(rpc.mock.calls[1])
  expect(rpc.mock.calls[2]![1].p_expected_revision).toBe(1)
})
it('rejects invalid DST and overlapping intervals and keeps unedited instants', () => {
  const edit = {
    zone: 'Europe/Berlin',
    delivery: 'online',
    venue: '',
    slots: [{ start: '2026-10-25T02:30', end: '2026-10-25T03:30' }],
  }
  expect(() => draftPayload(edit)).toThrow('invalid_time')
  const original = { id: actor, starts_at: '2026-10-25T01:30:09Z', ends_at: '2026-10-25T02:30:00Z' }
  const changed = draftPayload(
    { ...edit, slots: [{ ...edit.slots[0]!, original }] },
    { revision: 1, time_zone: edit.zone, delivery_type: 'online', venue: '', sessions: [original] },
  )
  expect(changed.sessions[0]).toEqual(original)
  const double = structuredClone(draft)
  double.run.sessions.push(double.run.sessions[0]!)
  expect(() => confirmation(double, options, false)).toThrow('invalid_time')
})
it('checks academy scope and revision on publication and assignment changes', async () => {
  const { ctx, rpc } = fixture({ published: true, capacity: 23 }, { status: 'cancelled' })
  const room = { id: target, access: { manager: true }, writable: true, academy: true } as CourseWorkspace
  await expect(
    publish(ctx, { ...room, writable: false }, { published: false, capacity: null }, 10),
  ).rejects.toThrow('denied')
  await publish(ctx, room, { published: true, capacity: 10 }, 23)
  expect(rpc).toHaveBeenCalledWith('academy_set_course_capacity', {
    p_course_id: target,
    p_expected_capacity: 10,
    p_capacity: 23,
  })
  await assign(
    ctx,
    room,
    [{ id: actor, name: 'Beispiel', assignment_id: org }],
    actor,
    'Termin abgesagt',
    request,
  )
  expect(rpc).toHaveBeenCalledWith('academy_release_course_instructor', {
    p_course_id: target,
    p_claim_id: org,
    p_reason: 'Termin abgesagt',
    p_request_id: request,
  })
})
