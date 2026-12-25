import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import {
  loadCompletionPolicy,
  pinCompletionPolicyForLearner,
  publishCompletionPolicy,
  revokeCompletionCertificate,
  setCompletionException,
  verifyLearnerCompletion,
} from '../app/lib/course-completion-policy'
import {
  loadCourseEvaluationComments,
  loadCourseEvaluations,
  saveCourseEvaluation,
} from '../app/lib/course-evaluations'

const runId = '11111111-1111-4111-8111-111111111111'
const userId = '22222222-2222-4222-8222-222222222222'
const certId = '33333333-3333-4333-8333-333333333333'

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

describe('course completion policy & revocation', () => {
  it('reads, publishes, pins, verifies, sets exceptions, and revokes certificates', async () => {
    const { ctx, rpc } = makeFixture([
      { head: null, framework: null, assignments: [], can_manage: true },
      1,
      1,
      1,
      1,
      { id: certId, saved: true },
      { id: certId, saved: true },
    ])
    expect((await loadCompletionPolicy(ctx, runId)).can_manage).toBe(true)
    expect(
      await publishCompletionPolicy(ctx, runId, 0, {
        attendancePercent: 80,
        assignmentId: null,
        competencyPin: null,
        competencyId: null,
        minimumLevelId: null,
        lecturerVerification: true,
        targetAt: null,
      }),
    ).toBe(1)
    expect(
      await pinCompletionPolicyForLearner(ctx, runId, { userId, policyVersion: 1, expectedVersion: 0 }),
    ).toBe(1)
    expect(
      await verifyLearnerCompletion(ctx, runId, {
        userId,
        policyVersion: 1,
        accepted: true,
        reason: 'Geprüft',
        expectedVersion: 0,
      }),
    ).toBe(1)
    expect(
      await setCompletionException(ctx, runId, {
        userId,
        policyVersion: 1,
        requirement: 'assignment',
        accepted: true,
        reason: 'Anerkannt',
        expectedVersion: 0,
      }),
    ).toBe(1)
    await revokeCompletionCertificate(ctx, {
      runId,
      academy: false,
      certificateId: certId,
      reason: 'Fehlbelegung',
    })
    expect(rpc).toHaveBeenLastCalledWith('course_workspace_action', {
      p_run_id: runId,
      p_action: 'completion_revoke',
      p_expected_version: 0,
      p_payload: { id: certId, reason: 'Fehlbelegung' },
    })
    await revokeCompletionCertificate(ctx, {
      runId,
      academy: true,
      certificateId: certId,
      reason: 'Korrektur',
    })
    expect(rpc).toHaveBeenLastCalledWith('academy_learning_action', {
      p_run_id: runId,
      p_action: 'completion_revoke',
      p_expected_version: 0,
      p_payload: { id: certId, reason: 'Korrektur' },
    })
  })
})

describe('course evaluations', () => {
  it('reads evaluations, saves a rating, and fetches paginated comments', async () => {
    const { ctx } = makeFixture([
      {
        completed: true,
        writable: true,
        targets: [{ rater_role: 'learner', subject_kind: 'lecturer', subject_id: userId, label: 'Ada' }],
        mine: [],
        summaries: [
          {
            rater_role: 'learner',
            subject_kind: 'lecturer',
            subject_id: userId,
            label: 'Ada',
            count: 3,
            average: 4.67,
            can_read_comments: true,
          },
        ],
      },
      {
        rater_role: 'learner',
        subject_kind: 'lecturer',
        subject_id: userId,
        label: 'Ada',
        score: 5,
        comment: 'Sehr gut',
        version: 1,
      },
      {
        items: [{ id: certId, comment: 'Sehr gut', score: 5 }],
        next: null,
      },
    ])
    const list = await loadCourseEvaluations(ctx, runId)
    expect(list.completed).toBe(true)
    const saved = await saveCourseEvaluation(ctx, {
      runId,
      raterRole: 'learner',
      subjectKind: 'lecturer',
      subjectId: userId,
      score: 5,
      comment: 'Sehr gut',
      expectedVersion: 0,
    })
    expect(saved.version).toBe(1)
    const comments = await loadCourseEvaluationComments(ctx, {
      runId,
      raterRole: 'learner',
      subjectKind: 'lecturer',
      subjectId: userId,
    })
    expect(comments.items).toHaveLength(1)
  })
})
