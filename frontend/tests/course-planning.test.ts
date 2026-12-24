import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  planSeries,
  inspectLinkedSchedule,
  scheduleChange,
  saveLinkedSchedule,
  runDraft,
  runPayload,
  saveRun,
  saveTemplate,
  seriesPayload,
  seriesReceipt,
  templateDraft,
  templatePayload,
} from '../app/lib/course-planning'
import { parseRunPlan, removeRun, runAttempt, reviewRun, runOperations } from '../app/lib/template-removal'
import { courseDetail } from '../app/lib/course-library'
const id = '45fb2907-cd06-4ad3-8547-775702ef9991'
const other = '45fb2907-cd06-4ad3-8547-775702ef9992'
const request = '45fb2907-cd06-4ad3-8547-775702ef9993'
const slot = { start: '2031-02-11T09:00', end: '2031-02-11T11:00' }
const draft = { ...runDraft(), template: id, company: other, slots: [slot] }
const access = { can_admin: true, kinds: ['course_run'] }
const review = {
  id,
  kind: 'course_run' as const,
  label: 'Analysis',
  plan_id: other,
  expires_at: '2099-01-01T10:00:00Z',
  can_confirm: true,
  blockers: [],
  counts: { 'public.course_runs': 1, 'public.course_sessions': 2 },
}
const receipt = { id, kind: review.kind, operation_id: request, status: 'pending' as const }
function fixture() {
  const session = { access_token: 'local-test', user: { id: other } } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const invoke = vi.fn().mockResolvedValue({ data: access })
  const abortSignal = vi.fn().mockResolvedValue({ data: id })
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = { auth: { getSession }, rpc, functions: { invoke } } as unknown as SupabaseClient
  const ctx = { client, session, permissions: ['courses.manage'], signal: new AbortController().signal }
  return { ctx, getSession, invoke, rpc, abortSignal, setHeader }
}
describe('course planning', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] }).setSystemTime(new Date('2030-01-01T12:00:00Z'))
  })
  afterEach(() => {
    vi.useRealTimers()
  })
  it('creates drafts only, orders sessions, rejects overlapping or invalid times', () => {
    const earlier = { ...slot, start: '2031-02-11T08:00', end: slot.start }
    const { p_payload, p_id } = runPayload({ ...draft, slots: [slot, earlier] })
    expect(p_id).toBeNull()
    expect(p_payload).toMatchObject({
      published: false,
      archived: false,
      template_id: id,
      organisation_id: other,
    })
    expect(p_payload.sessions[0]?.ends_at).toBe(new Date(slot.start).toISOString())
    for (const slots of [
      [],
      [slot, slot],
      [{ ...slot, start: slot.end }],
      [{ ...slot, end: 'bad' }],
      Array(61).fill(slot),
    ]) {
      expect(() => runPayload({ ...draft, slots })).toThrow()
    }
  })
  it('retains the original timestamp precision and never silently reassigns or edits linked runs', () => {
    const starts_at = '2031-06-02T09:00:56.123400Z'
    const run = courseDetail(
      [
        {
          id,
          template_id: id,
          organisation_id: other,
          organisations: null,
          created_at: starts_at,
          archived_at: null,
          published: true,
          course_templates: null,
          delivery_type: 'online',
          venue: null,
          teaching_language: 'de',
          time_zone: 'Europe/London',
          jobs: [],
          course_sessions: [{ id, starts_at, ends_at: '2031-06-02T10:00:00Z' }],
        },
      ],
      id,
    )!
    const values = runDraft(run)
    expect(runPayload(values, run).p_payload).toMatchObject({
      time_zone: run.time_zone,
      sessions: [{ starts_at }],
      published: true,
    })
    expect(() => runPayload({ ...values, company: '' }, run)).toThrow('locked')
    expect(() =>
      runPayload(values, { ...run, jobs: [{ id, title: 'Kurs', status: 'open', company_internal: false }] }),
    ).toThrow('locked')
  })
  it('preserves topic links and omits independently protected details', async () => {
    const item = {
      id,
      title: 'Analyse',
      description: null,
      syllabus: null,
      prerequisites: null,
      exam_required: true,
      archived_at: null,
      owner_organisation_id: other,
      building_block_id: null,
      building_block_source_id: null,
      course_template_topics: [{ topic_id: other }],
    }
    const values = templateDraft(item)
    const payload = templatePayload(values, item)
    expect(payload.p_payload.topic_ids).toEqual([other])
    expect(templatePayload({ ...values, topic_ids: [id] }, item).p_payload.topic_ids).toEqual([id])
    expect(() => templatePayload({ ...values, topic_ids: [other, other] }, item)).toThrow()
    expect(payload.p_payload).not.toHaveProperty('owner_organisation_id')
    expect(payload.p_payload).not.toHaveProperty('planning_budget')
    const fees = templatePayload(
      { ...values, budget_amount: '12,5', budget_currency: 'CHF', budget_unit: 'per_day' },
      item,
    )
    expect(fees.p_payload.planning_budget).toEqual({ amount: 12.5, currency: 'CHF', rate_unit: 'per_day' })
    expect(() => templatePayload({ ...values, budget_amount: 'abc' }, item)).toThrow()
    expect(templatePayload({ ...values, owner: id }, item).p_payload).not.toHaveProperty(
      'owner_organisation_id',
    )
    expect(templatePayload({ ...values, owner: id }).p_payload.owner_organisation_id).toBe(id)
    const { ctx, rpc, setHeader } = fixture()
    await saveTemplate(ctx, values, item)
    expect(rpc).toHaveBeenCalledWith('save_course_template', payload)
    expect(setHeader).toHaveBeenCalledWith('X-Luminovia-Editor', 'course-v1')
  })
  it('pins credentials, blocks unauthorised or stale saves and rejects invalid responses', async () => {
    const { ctx, getSession, rpc, abortSignal, setHeader } = fixture()
    await expect(saveRun({ ...ctx, permissions: [] }, draft)).rejects.toThrow('denied')
    getSession.mockResolvedValue({ data: { session: null } })
    await expect(saveRun(ctx, draft)).rejects.toThrow()
    expect(rpc).not.toHaveBeenCalled()
    getSession.mockResolvedValue({ data: { session: ctx.session } })
    abortSignal.mockResolvedValueOnce({ data: null })
    await expect(saveRun(ctx, draft)).rejects.toThrow('unconfirmed')
    expect(setHeader).toHaveBeenCalledWith('Authorization', 'Bearer local-test')
  })
  it('previews weekly local starts then commits exactly the reviewed series with one retry key', async () => {
    const body = seriesPayload(draft, 2, 2)
    expect(body.p_runs[1]?.sessions[0]?.starts_at).toBe(new Date('2031-02-25T09:00').toISOString())
    const { ctx, rpc, abortSignal } = fixture()
    abortSignal
      .mockResolvedValueOnce({ data: { run_ids: [], conflicts: [] } })
      .mockResolvedValue({ data: { run_ids: [id, other], conflicts: [] } })
    await planSeries(ctx, body, null)
    await planSeries(ctx, body, request)
    await planSeries(ctx, body, request)
    expect(rpc).toHaveBeenNthCalledWith(1, 'plan_course_series', { ...body, p_request_id: null })
    for (const n of [2, 3])
      expect(rpc).toHaveBeenNthCalledWith(n, 'plan_course_series', { ...body, p_request_id: request })
  })
  it('validates series limits, conflict positions and the count and uniqueness of returned IDs', () => {
    expect(() =>
      seriesPayload({ ...draft, slots: [{ start: '2029-01-01T10:00', end: '2029-01-01T11:00' }] }, 2, 1),
    ).toThrow('past_series')
    for (const count of [1, 13, 2.1]) expect(() => seriesPayload(draft, count, 1)).toThrow()
    const body = seriesPayload(draft, 2, 1)
    const conflict = { run_no: 2, session_no: 1, reason: 'room' }
    expect(seriesReceipt({ run_ids: [], conflicts: [conflict] }, body, true).conflicts).toEqual([conflict])
    for (const run_ids of [[id], [id, id], []])
      expect(() => seriesReceipt({ run_ids, conflicts: [] }, body, true)).toThrow()
    expect(() =>
      seriesReceipt({ run_ids: [], conflicts: [{ ...conflict, session_no: 2 }] }, body, false),
    ).toThrow()
    expect(() => seriesReceipt({ run_ids: [id, other], conflicts: [] }, body, false)).toThrow()
  })
})
describe('linked course appointments', () => {
  const job = { id: request, title: 'Schulung', company_internal: false, status: 'draft' }
  const original = courseDetail(
    [
      {
        id,
        organisation_id: other,
        organisations: null,
        course_templates: null,
        course_sessions: [{ id, starts_at: '2032-04-04T10:00:00Z', ends_at: '2032-04-04T11:00:00Z' }],
        created_at: '2030-01-01T10:00:00Z',
        archived_at: null,
        published: false,
        time_zone: 'UTC',
        venue: null,
        delivery_type: 'online',
        teaching_language: null,
        jobs: [job],
      },
    ],
    id,
  )!
  const rights = {
    can_manage: true,
    can_edit: true,
    can_edit_schedule: true,
    organisation_id: other,
    version: 9,
  }
  const permissions = ['jobs.manage', 'courses.manage']
  it('pins one offer before loading fresh dates and sends only a reviewed schedule, retaining the retry key', async () => {
    const { ctx, rpc, abortSignal } = fixture()
    const actor = { ...ctx, permissions }
    abortSignal
      .mockResolvedValueOnce({ data: rights })
      .mockResolvedValueOnce({ data: [original] })
      .mockResolvedValue({ data: request })
    const plan = await inspectLinkedSchedule(actor, original)
    expect(rpc).toHaveBeenNthCalledWith(1, 'job_lifecycle', { p_job_id: job.id })
    expect(rpc).toHaveBeenNthCalledWith(
      2,
      'course_library',
      expect.objectContaining({ actor: ctx.session.user.id, run: id, assignments: true }),
    )
    expect(() => scheduleChange(plan, runDraft(plan.run).slots)).toThrow('unchanged')
    const change = scheduleChange(plan, [slot])
    await saveLinkedSchedule(actor, plan, change)
    await saveLinkedSchedule(actor, plan, change)
    for (const n of [3, 4])
      expect(rpc).toHaveBeenNthCalledWith(n, 'manage_job_offer', {
        p_job_id: request,
        p_action: 'edit',
        p_expected_version: 9,
        p_request_id: change.p_request_id,
        p_payload: {
          sessions: [
            { starts_at: new Date(slot.start).toISOString(), ends_at: new Date(slot.end).toISOString() },
          ],
        },
      })
    await expect(saveLinkedSchedule(actor, plan, { ...change, p_job_id: other })).rejects.toThrow('locked')
    await expect(saveLinkedSchedule(actor, plan, { ...change, p_expected_version: 10 })).rejects.toThrow(
      'locked',
    )
    expect(rpc).toHaveBeenCalledTimes(4)
  })
  it('refuses missing permission, multiple orders, closed schedules and changed associations', async () => {
    const { ctx, rpc, abortSignal } = fixture()
    const actor = { ...ctx, permissions }
    await expect(inspectLinkedSchedule(ctx, original)).rejects.toThrow('denied')
    await expect(inspectLinkedSchedule(actor, { ...original, jobs: [job, job] })).rejects.toThrow('locked')
    expect(rpc).not.toHaveBeenCalled()
    abortSignal
      .mockResolvedValueOnce({ data: { ...rights, can_edit_schedule: false } })
      .mockResolvedValueOnce({
        data: {
          job_id: job.id,
          version: 9,
          assignment_id: null,
          can_edit_schedule: false,
          can_edit_compensation: false,
          can_edit_gross: false,
          fields: {
            title: 'Schulung',
            description: null,
            location: null,
            delivery_type: 'online',
            time_zone: 'UTC',
            status: 'archived',
            terms: '',
            rate_unit: 'per_day',
            currency: 'EUR',
            requires_contract: false,
            claim_deadline: null,
            topic_ids: [],
            sessions: original.course_sessions.map((s) => ({ starts_at: s.starts_at, ends_at: s.ends_at })),
          },
        },
      })
      .mockResolvedValueOnce({ data: rights })
      .mockResolvedValueOnce({ data: [{ ...original, jobs: [{ ...job, id: other }] }] })
    await expect(inspectLinkedSchedule(actor, original)).rejects.toThrow('locked')
    await expect(inspectLinkedSchedule(actor, original)).rejects.toThrow('locked')
    expect(rpc).toHaveBeenCalledTimes(4)
  })
})
describe('course run deletion', () => {
  it('requires course_run kind permission before preview, confirmation or recovery and allows non-admin holders', async () => {
    const { ctx, invoke } = fixture()
    for (const data of [
      { ...access, can_admin: false, kinds: [] },
      { ...access, kinds: ['course_template'] },
    ]) {
      invoke.mockResolvedValue({ data })
      await expect(reviewRun(ctx, id)).rejects.toThrow('denied')
      await expect(removeRun(ctx, receipt)).rejects.toThrow('denied')
      await expect(removeRun(ctx, runAttempt(review, id, true, 'DELETE'))).rejects.toThrow('denied')
    }
    expect(invoke.mock.calls.every((call) => call[0].endsWith('/access'))).toBe(true)
    invoke
      .mockResolvedValueOnce({ data: { can_admin: false, kinds: ['course_run'] } })
      .mockResolvedValueOnce({ data: review })
    await expect(reviewRun(ctx, id)).resolves.toEqual(review)
  })
  it('restricts review to the matching single run and exact acknowledgement', () => {
    for (const invalid of [
      { kind: 'course_template' },
      { id: other },
      { counts: { 'public.course_runs': 2 } },
    ])
      expect(() => parseRunPlan({ ...review, ...invalid }, id)).toThrow()
    for (const invalid of [
      { can_confirm: false },
      { expires_at: '2000-01-01T00:00:00Z' },
      { blockers: [{ kind: 'protected', count: 1 }] },
    ])
      expect(() => runAttempt({ ...review, ...invalid }, id, true, 'DELETE')).toThrow()
    expect(() => runAttempt(review, id, false, 'DELETE')).toThrow()
    expect(() => runAttempt(review, id, true, 'delete')).toThrow()
  })
  it('sends the same confirmation on retry and validates operation identity before accepting completion', async () => {
    const { ctx, invoke } = fixture()
    const attempt = runAttempt(review, id, true, 'DELETE')
    invoke.mockResolvedValueOnce({ data: access }).mockResolvedValueOnce({ data: receipt })
    await expect(removeRun(ctx, attempt)).resolves.toEqual(receipt)
    invoke.mockResolvedValueOnce({ data: access }).mockResolvedValueOnce({ data: receipt })
    await expect(removeRun(ctx, attempt)).resolves.toEqual(receipt)
    expect(invoke.mock.calls[3]?.[1].body).toEqual(invoke.mock.calls[1]?.[1].body)
    expect(invoke).toHaveBeenLastCalledWith(
      'accounts/v1/deletions/confirm',
      expect.objectContaining({
        body: { confirmation: 'DELETE', plan_id: other, request_id: attempt.request_id },
      }),
    )
    invoke.mockResolvedValueOnce({ data: access }).mockResolvedValueOnce({
      data: {
        items: [receipt, { ...receipt, kind: 'course_template' }, { ...receipt, status: 'completed' }],
      },
    })
    expect(await runOperations(ctx)).toEqual([receipt])
    invoke
      .mockResolvedValueOnce({ data: access })
      .mockResolvedValueOnce({ data: { ...receipt, operation_id: other, status: 'completed' } })
    await expect(removeRun(ctx, receipt)).rejects.toThrow('receipt_mismatch')
  })
})
