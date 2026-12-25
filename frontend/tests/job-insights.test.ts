import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  favouritesPayloadSchema,
  leaveJobWaitlist,
  readJobWaitlist,
  readMyFavourites,
  readMyWaitlist,
  readRecommendedJobs,
  recommendedJobSchema,
  setJobWaitlist,
  toggleFavourite,
  waitlistEntrySchema,
  type JobInsightsContext,
} from '../app/lib/job-insights'
import { clearPortalQueries } from '../app/lib/query-client'

const USER_ID = '11111111-1111-4111-8111-111111111111'
const JOB_ID = '22222222-2222-4222-8222-222222222222'
const TOPIC_ID = '33333333-3333-4333-8333-333333333333'
const ORG_ID = '44444444-4444-4444-8444-444444444444'

type RpcCall = { name: string; args: Record<string, unknown> }

function makeClient(responses: Record<string, unknown>, calls: RpcCall[]) {
  const session = {
    access_token: 'test-token',
    user: { id: USER_ID },
  } as unknown as Session

  const client = {
    auth: {
      getSession: vi.fn(async () => ({ data: { session }, error: null })),
    },
    rpc: vi.fn((name: string, args: Record<string, unknown>) => {
      calls.push({ name, args })
      const builder = {
        setHeader: vi.fn(() => builder),
        abortSignal: vi.fn(async () => ({
          data: responses[name],
          error: null,
          status: 200,
        })),
      }
      return builder
    }),
  } as unknown as SupabaseClient

  const ctx: JobInsightsContext = {
    client,
    session,
    signal: new AbortController().signal,
  }
  return ctx
}

describe('job-insights schemas', () => {
  it('validates recommendedJobSchema matching Rust payload', () => {
    const parsed = recommendedJobSchema.parse({
      id: JOB_ID,
      title: 'TypeScript Intensivtraining',
      customer: 'Acme GmbH',
      starts_at: '2027-01-15T08:00:00Z',
      time_zone: 'Europe/Berlin',
      topic_matches: 2,
      favourite_topic: true,
      favourite_customer: false,
    })
    expect(parsed.topic_matches).toBe(2)
    expect(parsed.favourite_topic).toBe(true)
    expect(() =>
      recommendedJobSchema.parse({
        ...parsed,
        topic_matches: -1,
      }),
    ).toThrow()
    expect(() =>
      recommendedJobSchema.parse({
        ...parsed,
        id: 'not-a-uuid',
      }),
    ).toThrow()
  })

  it('validates favouritesPayloadSchema for topics and organisations', () => {
    const parsed = favouritesPayloadSchema.parse({
      items: [
        {
          kind: 'topic',
          id: TOPIC_ID,
          label: 'TypeScript',
          created_at: '2026-12-20T10:00:00Z',
        },
        {
          kind: 'organisation',
          id: ORG_ID,
          label: 'Acme GmbH',
          created_at: '2026-12-21T10:00:00Z',
        },
      ],
      organisations: [{ id: ORG_ID, label: 'Acme GmbH' }],
    })
    expect(parsed.items).toHaveLength(2)
    expect(parsed.organisations).toHaveLength(1)
    expect(() =>
      favouritesPayloadSchema.parse({
        items: [
          {
            kind: 'job',
            id: JOB_ID,
            label: 'Invalid',
            created_at: '2026-12-21T10:00:00Z',
          },
        ],
        organisations: [],
      }),
    ).toThrow()
  })

  it('validates waitlistEntrySchema with and without joined_at', () => {
    const withTimestamp = waitlistEntrySchema.parse({
      job_id: JOB_ID,
      title: 'Cloud Workshop',
      joined: true,
      available: false,
      can_join: false,
      joined_at: '2026-12-19T14:30:00Z',
    })
    expect(withTimestamp.joined_at).toBe('2026-12-19T14:30:00Z')

    const left = waitlistEntrySchema.parse({
      job_id: JOB_ID,
      title: '',
      joined: false,
      available: false,
      can_join: false,
    })
    expect(left.joined).toBe(false)
    expect(left.joined_at).toBeUndefined()
  })
})

describe('job-insights cache and mutations', () => {
  beforeEach(() => {
    clearPortalQueries()
  })

  afterEach(() => {
    clearPortalQueries()
    vi.restoreAllMocks()
  })

  it('toggleFavourite calls set_favourite and invalidates favourites and recommended-jobs caches', async () => {
    const calls: RpcCall[] = []
    const ctx = makeClient(
      {
        recommended_jobs: [
          {
            id: JOB_ID,
            title: 'Rust Grundlagen',
            customer: 'Acme GmbH',
            starts_at: '2027-02-01T09:00:00Z',
            time_zone: 'Europe/Berlin',
            topic_matches: 1,
            favourite_topic: false,
            favourite_customer: false,
          },
        ],
        my_favourites: {
          items: [],
          organisations: [{ id: ORG_ID, label: 'Acme GmbH' }],
        },
        set_favourite: true,
      },
      calls,
    )

    await readRecommendedJobs(ctx)
    await readRecommendedJobs(ctx)
    await readMyFavourites(ctx, 'Acme')
    await readMyFavourites(ctx, ' acme ')
    expect(calls.filter((c) => c.name === 'recommended_jobs')).toHaveLength(1)
    expect(calls.filter((c) => c.name === 'my_favourites')).toHaveLength(1)
    expect(calls.find((c) => c.name === 'my_favourites')?.args).toEqual({ p_search: 'Acme' })

    const enabled = await toggleFavourite(ctx, 'organisation', ORG_ID, true)
    expect(enabled).toBe(true)
    expect(calls.find((c) => c.name === 'set_favourite')?.args).toEqual({
      p_kind: 'organisation',
      p_id: ORG_ID,
      p_enabled: true,
    })

    await readRecommendedJobs(ctx)
    await readMyFavourites(ctx, 'Acme')
    expect(calls.filter((c) => c.name === 'recommended_jobs')).toHaveLength(2)
    expect(calls.filter((c) => c.name === 'my_favourites')).toHaveLength(2)
  })

  it('leaveJobWaitlist sends p_join false and invalidates waitlist cache', async () => {
    const calls: RpcCall[] = []
    const ctx = makeClient(
      {
        my_job_waitlist: [
          {
            job_id: JOB_ID,
            title: 'Kubernetes Praxis',
            joined: true,
            available: false,
            can_join: false,
            joined_at: '2026-12-10T08:00:00Z',
          },
        ],
        set_job_waitlist: {
          job_id: JOB_ID,
          title: '',
          joined: false,
          available: false,
          can_join: false,
        },
      },
      calls,
    )

    await readMyWaitlist(ctx)
    await readMyWaitlist(ctx)
    expect(calls.filter((c) => c.name === 'my_job_waitlist')).toHaveLength(1)

    const result = await leaveJobWaitlist(ctx, JOB_ID)
    expect(result).toEqual({
      job_id: JOB_ID,
      title: '',
      joined: false,
      available: false,
      can_join: false,
    })
    expect(calls.find((c) => c.name === 'set_job_waitlist')?.args).toEqual({
      p_job_id: JOB_ID,
      p_join: false,
    })

    await readMyWaitlist(ctx)
    expect(calls.filter((c) => c.name === 'my_job_waitlist')).toHaveLength(2)
  })

  it('readJobWaitlist caches per job and setJobWaitlist joins and invalidates cache', async () => {
    const calls: RpcCall[] = []
    const ctx = makeClient(
      {
        job_waitlist: {
          job_id: JOB_ID,
          title: 'Kubernetes Praxis',
          joined: false,
          available: true,
          can_join: true,
        },
        set_job_waitlist: {
          job_id: JOB_ID,
          title: 'Kubernetes Praxis',
          joined: true,
          available: true,
          can_join: false,
        },
      },
      calls,
    )

    const initial = await readJobWaitlist(ctx, JOB_ID)
    expect(initial.joined).toBe(false)
    await readJobWaitlist(ctx, JOB_ID)
    expect(calls.filter((c) => c.name === 'job_waitlist')).toHaveLength(1)
    expect(calls.find((c) => c.name === 'job_waitlist')?.args).toEqual({ p_job_id: JOB_ID })

    const joined = await setJobWaitlist(ctx, JOB_ID, true)
    expect(joined.joined).toBe(true)
    expect(calls.find((c) => c.name === 'set_job_waitlist')?.args).toEqual({
      p_job_id: JOB_ID,
      p_join: true,
    })

    await readJobWaitlist(ctx, JOB_ID)
    expect(calls.filter((c) => c.name === 'job_waitlist')).toHaveLength(2)
  })
})
