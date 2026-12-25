import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import { adopt, presetForm, presetRequest, writePreset } from '../app/lib/course-presets'
import { seriesPayload, runDraft } from '../app/lib/course-planning'
import { readSeries, editPatterns, revisionRequest, reviseSeries } from '../app/lib/course-revision'
import { archivePage, applyArchive, archivePayload } from '../app/lib/course-archive'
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
const series = {
  revision: 'a'.repeat(64),
  time_zone: 'Europe/Berlin',
  runs: [target, org].map((id) => ({ id, editable: id === target, sessions: [], pattern: null })),
}
it('adopts time zone and delivery only by consent and pins the same company for all runs', () => {
  const form = {
    ...presetForm(),
    zone: 'Europe/Berlin',
    start: '08:15',
    end: '16:00',
    name: 'Beispiel',
    mode: 'onsite',
  }
  const row = { ...presetRequest(form), id: target, revision: 2, archived_at: null }
  expect(adopt(org, row, false, false, false)).toMatchObject({
    selection: { apply_delivery: false },
    zone: undefined,
    delivery: undefined,
    times: false,
  })
  const defaults = adopt(org, row, true, true, true)
  expect(defaults).toMatchObject({ zone: form.zone, delivery: 'onsite', times: true })
  const values = {
    ...runDraft(),
    company: org,
    template: actor,
    delivery: 'onsite' as const,
    venue: 'Berlin',
  }
  const request = seriesPayload(values, 2, 1, [target], defaults.selection)
  expect(request.p_runs[0]).toMatchObject({
    class_id: target,
    operational_preset: { id: target, revision: 2, apply_delivery: true },
  })
  expect(request.p_runs[1]).not.toHaveProperty('class_id')
  expect(() => seriesPayload({ ...values, company: actor }, 2, 1, [], defaults.selection)).toThrow('company')
  expect(() => presetRequest({ ...form, end: '08:00' })).toThrow('clocks')
})
it('requires a new preset revision and rejects a stale receipt', async () => {
  const payload = presetRequest({ ...presetForm(), name: 'Beispiel' })
  const row = { ...payload, id: target, revision: 1, archived_at: null }
  const { ctx, rpc } = fixture(row, row)
  await writePreset(ctx, org, undefined, payload)
  expect(rpc).toHaveBeenCalledWith('save_training_operational_preset', {
    p_organisation_id: org,
    p_preset_id: null,
    p_expected_revision: 0,
    p_payload: payload,
  })
  await expect(writePreset(ctx, org, row, payload)).rejects.toThrow('receipt')
})
function proposal() {
  const edits = editPatterns(series)
  Object.assign(edits[0]!, {
    selected: true,
    first_day: '2035-09-10',
    days: '2',
    excluded_dates: '2035-09-11',
  })
  return revisionRequest(series, target, edits)
}
it('pins the requested series and prevents editing protected runs', async () => {
  const { ctx } = fixture(series, series)
  expect(await readSeries(ctx, target)).toEqual(series)
  await expect(readSeries(ctx, actor)).rejects.toThrow('series_scope')
  const edits = editPatterns(series)
  edits[1]!.selected = true
  expect(() => revisionRequest(series, target, edits)).toThrow('locked')
})
it('reviews the exact future sessions before submitting the same revision', async () => {
  const body = proposal()
  expect(body.p_changes[0]?.sessions.map((slot) => Date.parse(slot.starts_at))).toEqual(
    ['2035-09-10T07:00Z', '2035-09-12T07:00Z'].map((v) => Date.parse(v)),
  )
  const { ctx, rpc } = fixture({ run_ids: [], conflicts: [] }, { run_ids: [target], conflicts: [] })
  await reviseSeries(ctx, body, false)
  await reviseSeries(ctx, body, true)
  expect(rpc.mock.calls).toEqual([
    ['revise_course_series', body],
    ['revise_course_series', { ...body, p_confirm: true }],
  ])
})
it('rejects unknown changed runs and off-scope conflicts', async () => {
  const { ctx } = fixture(
    { run_ids: [org], conflicts: [] },
    { run_ids: [], conflicts: [{ run_no: 2, session_no: 1, reason: 'room' }] },
  )
  await expect(reviseSeries(ctx, proposal(), true)).rejects.toThrow('revision_receipt')
  await expect(reviseSeries(ctx, proposal(), false)).rejects.toThrow('revision_receipt')
})
it('archive pins prior state and rejects duplicates, partial receipts and mixed scopes', async () => {
  const items = [actor, target].map((id) => ({
    id,
    organisation_id: org,
    published: false,
    archived_at: null,
    title: 'Test',
    organisation_name: 'Beispiel',
    time_zone: 'UTC',
    starts_at: null,
  }))
  const { ctx, rpc } = fixture({ items, has_more: false }, 2, 3, { items, has_more: false })
  expect(await archivePage(ctx, false, 50)).toEqual({ items, has_more: false })
  expect(rpc).toHaveBeenCalledWith('academy_course_archive_runs', { p_archived: false, p_offset: 50 })
  await applyArchive(ctx, items, true)
  expect(rpc).toHaveBeenCalledWith('archive_course_runs', {
    p_archive: true,
    p_items: [actor, target].map((id) => ({ id, organisation_id: org, published: false, archived_at: null })),
  })
  await expect(applyArchive(ctx, items, true)).rejects.toThrow('archive_receipt')
  await expect(archivePage(ctx, true, 50)).rejects.toThrow('archive_scope')
  expect(() => archivePayload([...items, ...items], true)).toThrow('archive_state')
  expect(() => archivePayload(items, false)).toThrow('archive_state')
})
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
