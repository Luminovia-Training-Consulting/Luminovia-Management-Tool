import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import {
  readWeightedGradebook,
  releaseWeightedGrade,
  reviewWeightedGrade,
  saveWeightedPolicy,
  setWeightedExemption,
} from '../app/lib/course-gradebook'

const runId = '11111111-1111-4111-8111-111111111111'
const userId = '22222222-2222-4222-8222-222222222222'

function makeFixture(responses: unknown[]) {
  const session = { access_token: 'tok', user: { id: userId } } as Session
  const abortSignal = vi.fn()
  for (const data of responses) {
    abortSignal.mockResolvedValueOnce({ data, error: null })
  }
  const rpc = vi.fn(() => ({ setHeader: () => ({ abortSignal }) }))
  const client = {
    auth: { getSession: vi.fn(async () => ({ data: { session } })) },
    rpc,
  } as unknown as SupabaseClient
  return { ctx: { client, session, signal: new AbortController().signal }, rpc }
}

describe('course-gradebook weighted helpers (re-exported)', () => {
  it('parses weighted gradebook page and executes policy, exempt, review, and release commands', async () => {
    const { ctx, rpc } = makeFixture([
      {
        can_manage: true,
        policy: {
          version: 1,
          threshold: 60,
          missing_required: 'block',
          separate_reviewer: true,
          items: [{ key: 'quiz', weight: 100, treatment: 'required', category_id: null, label: null }],
          categories: [],
          created_at: '2026-12-01T10:00:00Z',
        },
        sources: [{ key: 'quiz', label: null }],
        preview: {
          policy_version: 1,
          threshold: 60,
          missing_required: 'block',
          passed: true,
          percent: 82.5,
          components: [
            {
              key: 'quiz',
              weight: 100,
              treatment: 'required',
              category_id: null,
              label: null,
              status: 'graded',
              score: 82.5,
            },
          ],
        },
        fingerprint: 'abc123',
        review: null,
        exemptions: {},
        latest_release: 0,
        history: [],
        next_before: null,
      },
      { version: 2 },
      { version: 1 },
      { version: 1 },
      { version: 1 },
    ])

    const page = await readWeightedGradebook(ctx, runId, userId, null)
    expect(page.preview?.percent).toBe(82.5)
    expect(
      await saveWeightedPolicy(ctx, runId, 1, {
        threshold: 70,
        missing_required: 'zero',
        separate_reviewer: false,
        categories: [],
        items: [{ key: 'quiz', weight: 100, treatment: 'required', category_id: null }],
      }),
    ).toBe(2)
    expect(
      await setWeightedExemption(ctx, runId, 2, {
        userId,
        key: 'quiz',
        excused: true,
        reason: 'Attest liegt vor',
        expectedExemption: 0,
      }),
    ).toBe(1)
    expect(
      await reviewWeightedGrade(ctx, runId, 2, {
        userId,
        expectedReview: 0,
        expectedRelease: 0,
        fingerprint: 'abc123',
        reason: '',
      }),
    ).toBe(1)
    expect(
      await releaseWeightedGrade(ctx, runId, 2, {
        userId,
        expectedReview: 1,
        expectedRelease: 0,
      }),
    ).toBe(1)
    expect(rpc).toHaveBeenCalledTimes(5)
  })
})
