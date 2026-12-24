import { describe, it, expect, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { acceptOffer, claimConsent, inspectOffer, overlaps } from '../app/lib/job-claim'
import { discoveryFilters, defaultJobFilters, parseJob } from '../app/lib/jobs'
import { assignmentHistory } from '../app/lib/orders'

const actor = '22ad2ff3-f8ae-49be-95e3-ae552c52be62'
const id = '7ae903a3-b653-436a-9b99-197510f09acf'
const claim = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a'
const key = '3c3cf8cb-ee75-4115-b275-6282448d1640'
const starts_at = '2035-03-01T10:00:00Z'
const ends_at = '2035-03-01T12:00:00Z'
const slot = { id: key, job_id: id, starts_at, ends_at }
const offer = parseJob(
  {
    id,
    title: 'Test',
    description: '',
    customer_name: 'Koordination',
    status: 'published',
    open_positions: 1,
    capacity: 1,
    confirmed_count: 0,
    delivery_type: 'online',
    location: '',
    time_zone: 'Europe/Berlin',
    currency: 'EUR',
    amount: 120,
    total_amount: 120,
    rate_unit: 'fixed_total',
    job_sessions: [slot],
    claim_deadline: null,
    requires_contract: false,
    terms: 'Vereinbarung',
    terms_version: 3,
  },
  id,
)
const consent = claimConsent(offer, actor)
const assignment = {
  id: claim,
  lecturer_id: actor,
  job_id: id,
  status: 'confirmed',
  created_at: starts_at,
  terms_version: 2,
  terms: 'Akzeptierte Fassung',
  total_amount: 115,
  currency: 'EUR',
  assignment_sessions: [{ id: key, claim_id: claim, released_at: null, starts_at, ends_at }],
}
function fixture(changes: Record<string, unknown> = {}) {
  const data: Record<string, unknown> = {
    job_detail: offer,
    session_directory: ['lecturer'],
    my_job_allocation: null,
    training_block_review: null,
    personal_calendar_window: { items: [], has_more: false },
    claim_job: { status: 'confirmed', claim_id: claim },
    ...changes,
  }
  const session = { user: { id: actor }, access_token: 'example' } as Session
  const getSession = vi.fn(async () => ({ data: { session } }))
  const rpc = vi.fn((...[name]: [string, unknown]) => {
    const call = {
      setHeader(key: string, value: string) {
        expect([key, value]).toEqual(['Authorization', 'Bearer example'])
        return call
      },
      async abortSignal() {
        return { data: data[name], error: null }
      },
    }
    return call
  })
  const controller = new AbortController()
  const client = { rpc, auth: { getSession } } as unknown as SupabaseClient
  return { ctx: { client, session, signal: controller.signal, permissions: [] }, controller, rpc, getSession }
}

describe('Auftragsannahme', () => {
  it('passes validated server-side filters and disallows malformed or inverted date ranges', () => {
    const selection = {
      ...defaultJobFilters,
      delivery: 'online',
      available_only: true,
      customer: ' Firma ',
      from: '2028-02-29',
    }
    expect(discoveryFilters(' Linux ', false, selection)).toMatchObject({
      q: 'Linux',
      customer: 'Firma',
      delivery: 'online',
      available_only: true,
      include_history: false,
      zone: 'Europe/Berlin',
    })
    expect(() => discoveryFilters('', false, { ...selection, to: '2028-01-01' })).toThrow()
    expect(() => discoveryFilters('', false, { ...selection, to: '2028-02-30' })).toThrow()
  })
  it('uses the immutable own allocation even when the offer has different terms', async () => {
    const { ctx, rpc } = fixture({ my_job_allocation: assignment })
    expect(await inspectOffer(ctx, offer)).toMatchObject({
      state: 'accepted',
      allocation: { terms_version: 2, total_amount: 115 },
    })
    await expect(acceptOffer(ctx, offer, consent, key)).resolves.toBe('already_assigned')
    expect(rpc.mock.calls.map(([name]) => name)).not.toContain('claim_job')
  })
  it.each([
    { session_directory: ['client'] },
    { session_directory: ['admin'] },
    { training_block_review: { job_id: id, provisional: true, eligibility: 'self_claim' } },
    { training_block_review: { job_id: id, provisional: false, eligibility: 'interest' } },
  ])('never posts on a restricted projection %o', async (patch) => {
    const { ctx, rpc } = fixture(patch)
    await expect(acceptOffer(ctx, offer, consent, key)).resolves.toBe('unavailable')
    expect(rpc.mock.calls.map(([name]) => name)).not.toContain('claim_job')
  })
  it('blocks restricted quotes without inventing a zero amount', async () => {
    const { ctx } = fixture()
    expect((await inspectOffer(ctx, { ...offer, amount: null })).state).toBe('closed')
    expect((await inspectOffer(ctx, { ...offer, total_amount: null })).state).toBe('closed')
    expect((await inspectOffer(ctx, { ...offer, amount: 0, total_amount: 0 })).state).toBe('ready')
  })
  it('refuses stale quote fields even if the server terms version did not change', async () => {
    const { ctx, rpc } = fixture({ job_detail: { ...offer, total_amount: 220 } })
    await expect(acceptOffer(ctx, offer, consent, key)).resolves.toBe('terms_changed')
    expect(rpc).toHaveBeenCalledOnce()
    await expect(acceptOffer(ctx, offer, claimConsent(offer, key), key)).rejects.toThrow('offer_changed')
  })
  it('pins the actor and sends only the terms version, job and retry identity', async () => {
    const { ctx, rpc } = fixture()
    expect(await acceptOffer(ctx, offer, consent, key)).toBe('confirmed')
    expect(rpc).toHaveBeenLastCalledWith('claim_job', {
      p_job_id: id,
      p_terms_version: 3,
      p_idempotency_key: key,
    })
    expect(rpc.mock.calls.filter(([name]) => name === 'claim_job')).toHaveLength(1)
  })
  it('accepts touching endpoints and ignores own slots but blocks other overlapping sessions', async () => {
    const item = {
      id: key,
      start: ends_at,
      end: '2035-03-01T14:00:00Z',
      description: '',
      title: '',
      job: claim,
    }
    expect(overlaps(offer, [item, { ...item, job: id, start: starts_at }])).toBe(false)
    const { ctx, rpc } = fixture({
      personal_calendar_window: { items: [{ ...slot, job_claims: { job_id: claim } }], has_more: false },
    })
    expect(await acceptOffer(ctx, offer, consent, key)).toBe('conflict')
    expect(rpc.mock.calls.map(([name]) => name)).not.toContain('claim_job')
  })
  it('stops work on different users, cancellation or missing receipts', async () => {
    const { ctx, rpc, controller, getSession } = fixture()
    getSession.mockResolvedValue({
      data: { session: { ...ctx.session, user: { id: claim }, access_token: 'new' } as Session },
    })
    await expect(acceptOffer(ctx, offer, consent, key)).rejects.toThrow('session_changed')
    controller.abort()
    await expect(acceptOffer(ctx, offer, consent, key)).rejects.toThrow()
    expect(rpc).not.toHaveBeenCalled()
    await expect(
      acceptOffer(fixture({ claim_job: { status: 'confirmed' } }).ctx, offer, consent, key),
    ).rejects.toThrow('claim_receipt')
  })
  it('treats assigned_lecturers or confirmed lifecycle claims as accepted even when ownAllocation is null', async () => {
    const courseRunId = '9d9f6f85-8f2a-4bb7-98b8-6f44a2a0be01'
    const assignedJob = {
      ...offer,
      course_run_id: courseRunId,
      assigned_lecturers: [{ id: actor, name: 'Test Lecturer' }],
    }
    const { ctx: listedCtx } = fixture()
    await expect(inspectOffer(listedCtx, assignedJob)).resolves.toMatchObject({
      state: 'accepted',
      jobId: id,
      courseRunId,
    })

    const { ctx: lifecycleCtx, rpc: lifecycleRpc } = fixture({
      session_directory: ['admin'],
      job_lifecycle: { claims: [{ lecturer_id: actor, status: 'confirmed', created_at: starts_at }] },
      job_related_navigation: { course_id: courseRunId },
    })
    const staffCtx = { ...lifecycleCtx, permissions: ['jobs.manage'] }
    await expect(inspectOffer(staffCtx, { ...offer, confirmed_count: 1 })).resolves.toMatchObject({
      state: 'restricted',
    })
    expect(lifecycleRpc.mock.calls.map(([name]) => name)).not.toContain('job_lifecycle')
  })
  it('requests personal changes in pages of 25, using the lookahead solely for pagination', async () => {
    const events = Array.from({ length: 26 }, () => ({
      id: crypto.randomUUID(),
      claim_id: claim,
      created_at: starts_at,
      event_type: 'cancelled',
      job_claims: { job_id: id, jobs: { title: 'Test' } },
    }))
    const { ctx, rpc } = fixture({ assignment_case_rows: events })
    expect(await assignmentHistory(ctx.client, ctx.session, 2, ctx.signal)).toEqual({
      events: events.slice(0, 25),
      more: true,
    })
    expect(rpc).toHaveBeenCalledExactlyOnceWith('assignment_case_rows', { p_actor: actor, p_page: 2 })
  })
})
