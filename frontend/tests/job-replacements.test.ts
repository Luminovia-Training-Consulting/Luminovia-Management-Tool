import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { readBoard, readBoardPage, transition, type BoardContext } from '../app/lib/job-board'
import { loadJobDirectEditSnapshot, saveJobDirectEdit } from '../app/lib/job-direct-edit'
import { searchReplacementCandidates } from '../app/lib/job-replacements'
import { discoverJobs } from '../app/lib/jobs'
import { clearPortalQueries } from '../app/lib/query-client'
import type { ScopedRpc } from '../app/lib/scoped-rpc'

const USER_ID = '11111111-1111-4111-8111-111111111111'
const JOB_ID = '22222222-2222-4222-8222-222222222222'
const CLAIM_ID = '33333333-3333-4333-8333-333333333333'
const REQ_ID = '44444444-4444-4444-8444-444444444444'
const LECTURER_ID = '55555555-5555-4555-8555-555555555555'

function makeSessionClient(handler: (name: string, args: Record<string, unknown>) => unknown) {
  const session = {
    access_token: 'tok',
    user: { id: USER_ID },
  } as unknown as Session
  const calls: Array<{ name: string; args: Record<string, unknown> }> = []
  const client = {
    auth: {
      getSession: vi.fn(async () => ({ data: { session }, error: null })),
    },
    rpc: vi.fn((name: string, args: Record<string, unknown>) => {
      calls.push({ name, args })
      const builder = {
        setHeader: vi.fn(() => builder),
        abortSignal: vi.fn(async () => {
          const result = await handler(name, args)
          if (result && typeof result === 'object' && '__error' in result) {
            return { data: null, error: (result as { __error: unknown }).__error, status: 403 }
          }
          return { data: result, error: null, status: 200 }
        }),
      }
      return builder
    }),
  } as unknown as SupabaseClient
  return { client, session, calls, signal: new AbortController().signal }
}

describe('O2-C jobs fixes', () => {
  beforeEach(() => clearPortalQueries())
  afterEach(() => {
    clearPortalQueries()
    vi.restoreAllMocks()
  })

  it('searchReplacementCandidates calls substitution_candidates, sanitizes input, and handles null', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce([{ id: LECTURER_ID, display_name: 'Dr. Clara' }])
      .mockResolvedValueOnce(null) as unknown as ScopedRpc

    const rows = await searchReplacementCandidates(rpc, CLAIM_ID, '  Clara\0  ')
    expect(rows).toEqual([{ id: LECTURER_ID, display_name: 'Dr. Clara' }])
    expect(rpc).toHaveBeenNthCalledWith(1, 'substitution_candidates', {
      p_claim_id: CLAIM_ID,
      p_search: 'Clara',
      p_limit: 50,
    })

    const empty = await searchReplacementCandidates(rpc, CLAIM_ID, '')
    expect(empty).toEqual([])
  })

  it('readBoardPage forwards p_include_lecturers: false and SWR-caches reads while transition forces fresh readBoard', async () => {
    const offer = {
      id: JOB_ID,
      title: 'Cloud Ops',
      status: 'draft',
      version: 2,
      capacity: 1,
      confirmed_count: 0,
      created_at: '2026-12-20T10:00:00Z',
      course_run_id: null,
      assigned_lecturers: [],
      can_transition: true,
    }
    const { client, session, calls, signal } = makeSessionClient((name) => {
      if (name === 'job_board_page') {
        return {
          items: [offer],
          has_more: false,
          next_before_at: null,
          next_before_id: null,
          lecturers: [],
        }
      }
      if (name === 'job_board') return [offer]
      if (name === 'manage_job_offer') return JOB_ID
      return null
    })
    const ctx: BoardContext = { client, session, permissions: ['jobs.manage'], signal }

    await readBoardPage(ctx, { limit: 50, search: 'Cloud', include_lecturers: false })
    await readBoardPage(ctx, { limit: 50, search: 'Cloud', include_lecturers: false })
    const pageCalls = calls.filter((c) => c.name === 'job_board_page')
    expect(pageCalls).toHaveLength(1)
    expect(pageCalls[0]?.args.p_include_lecturers).toBe(false)

    await readBoard(ctx)
    await readBoard(ctx)
    expect(calls.filter((c) => c.name === 'job_board')).toHaveLength(1)

    await transition(ctx, { offer: { ...offer, status: 'draft' }, target: 'published', key: REQ_ID })
    expect(calls.filter((c) => c.name === 'job_board')).toHaveLength(2)
  })

  it('discoverJobs SWR-caches first-page reads by normalized filters', async () => {
    const card = {
      id: JOB_ID,
      title: 'TypeScript',
      description: 'Basics',
      customer_name: 'Acme',
      status: 'published',
      delivery_type: 'online',
      location: '',
      time_zone: 'Europe/Berlin',
      total_amount: 1000,
      currency: 'EUR',
      first_starts_at: '2035-01-10T09:00:00Z',
      session_count: 1,
    }
    const { client, session, calls, signal } = makeSessionClient(() => ({
      items: [card],
      has_more: false,
      next_cursor: null,
    }))

    await discoverJobs(client, session, ' TypeScript ', false, null, [], signal)
    await discoverJobs(client, session, 'TypeScript', false, null, [], signal)
    expect(calls.filter((c) => c.name === 'job_discovery')).toHaveLength(1)

    await discoverJobs(client, session, 'TypeScript', false, null, [], signal, undefined, { force: true })
    expect(calls.filter((c) => c.name === 'job_discovery')).toHaveLength(2)
  })

  it('job-direct-edit falls back to metadata-only when snapshot is denied and lifecycle allows metadata edit', async () => {
    const { client, session, calls, signal } = makeSessionClient((name) => {
      if (name === 'job_direct_edit_snapshot') {
        return { __error: { code: '42501', message: 'denied' } }
      }
      if (name === 'job_lifecycle') {
        return {
          version: 3,
          capacity: 1,
          confirmed_count: 0,
          can_edit: false,
          can_edit_metadata: true,
          can_edit_schedule: false,
          can_edit_course_details: false,
        }
      }
      if (name === 'job_detail') {
        return {
          id: JOB_ID,
          title: 'Alt',
          description: 'Beschreibung',
          customer_name: 'Acme',
          status: 'draft',
          delivery_type: 'online',
          location: '',
          time_zone: 'Europe/Berlin',
          total_amount: 500,
          currency: 'EUR',
          capacity: 1,
          open_positions: 0,
          confirmed_count: 0,
          claim_deadline: null,
          requires_contract: false,
          terms: '',
          job_sessions: [],
        }
      }
      if (name === 'manage_job_offer') return JOB_ID
      return null
    })

    const snap = await loadJobDirectEditSnapshot({ client, session, signal }, JOB_ID)
    expect(snap.metadataOnly).toBe(true)
    expect(snap.canEditCourseDetails).toBe(false)

    await saveJobDirectEdit({ client, session, signal }, snap, { ...snap.initial, title: 'Neu' }, REQ_ID)
    expect(calls.find((c) => c.name === 'manage_job_offer')?.args).toEqual({
      p_job_id: JOB_ID,
      p_expected_version: 3,
      p_action: 'edit_metadata',
      p_request_id: REQ_ID,
      p_payload: { title: 'Neu' },
    })
  })

  it('job-direct-edit supports 0-session -> added session, honors can_edit_course_details, validates deadline vs first session, and sends commercial fields without p_admin_override', async () => {
    const { client, session, calls, signal } = makeSessionClient((name) => {
      if (name === 'job_direct_edit_snapshot') {
        return {
          job_id: JOB_ID,
          version: 4,
          assignment_id: null,
          can_edit_compensation: true,
          can_edit_gross: false,
          fields: {
            title: 'Rust Workshop',
            description: '',
            location: '',
            time_zone: 'Europe/Berlin',
            delivery_type: 'online',
            status: 'draft',
            terms: '',
            currency: 'EUR',
            rate_unit: 'per_day',
            requires_contract: false,
            amount: 400,
            total_amount: 800,
            gross_amount: null,
            gross_total_amount: null,
            claim_deadline: null,
            sessions: [],
          },
        }
      }
      if (name === 'job_lifecycle') {
        return {
          version: 4,
          capacity: 1,
          confirmed_count: 0,
          can_edit: true,
          can_edit_metadata: true,
          can_edit_schedule: true,
          can_edit_course_details: false,
        }
      }
      if (name === 'apply_job_direct_edit') {
        return { job_id: JOB_ID, version: 5, assignment_id: null, amendment_id: null }
      }
      return null
    })

    const snap = await loadJobDirectEditSnapshot({ client, session, signal }, JOB_ID)
    expect(snap.canEditCourseDetails).toBe(false)
    expect(snap.initial.sessions).toHaveLength(0)

    await expect(
      saveJobDirectEdit(
        { client, session, signal },
        snap,
        {
          ...snap.initial,
          claimDeadline: '2035-06-10T10:00',
          sessions: [{ start: '2035-06-01T09:00', end: '2035-06-01T12:00' }],
        },
        REQ_ID,
      ),
    ).rejects.toThrow(/Annahmefrist darf nicht nach dem ersten Termin liegen/)

    await saveJobDirectEdit(
      { client, session, signal },
      snap,
      {
        ...snap.initial,
        deliveryType: 'onsite', // ignored because canEditCourseDetails === false
        claimDeadline: '2035-05-31T10:00',
        sessions: [{ start: '2035-06-01T09:00', end: '2035-06-01T12:00' }],
        currency: 'CHF',
        requiresContract: true,
        amount: '450.00',
        totalAmount: '900.00',
        status: 'published',
      },
      REQ_ID,
    )

    const editCall = calls.find((c) => c.name === 'apply_job_direct_edit')
    expect(editCall).toBeDefined()
    expect(editCall?.args).not.toHaveProperty('p_admin_override')
    const payload = editCall?.args.p_payload as Record<string, unknown>
    expect(payload).not.toHaveProperty('delivery_type')
    expect(payload).toMatchObject({
      currency: 'CHF',
      requires_contract: true,
      amount: 450,
      total_amount: 900,
      status: 'published',
    })
    expect(Array.isArray(payload.sessions)).toBe(true)
    expect((payload.sessions as unknown[]).length).toBe(1)
  })
})
