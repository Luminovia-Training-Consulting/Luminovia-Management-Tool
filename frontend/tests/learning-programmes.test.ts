import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import {
  enrolLearningProgram,
  loadLearningProgramClassProgress,
  loadLearningProgramCohortGrades,
  loadLearningProgramGradeReport,
  loadLearningPrograms,
  saveLearningProgram,
  setLearningProgramPathException,
  setLearningProgramPrerequisite,
  startLearningProgramCourse,
} from '../app/lib/learning-programmes'

const progId = '11111111-1111-4111-8111-111111111111'
const orgId = '22222222-2222-4222-8222-222222222222'
const userId = '33333333-3333-4333-8333-333333333333'
const courseA = '44444444-4444-4444-8444-444444444444'
const courseB = '55555555-5555-4555-8555-555555555555'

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

describe('learning-programmes lib', () => {
  it('loads directory and detail with Zod validation', async () => {
    const { ctx, rpc } = makeFixture([
      {
        programs: [{ id: progId, title: 'Onboarding', organisation_name: 'ACME', archived: false }],
        organisations: [{ id: orgId, name: 'ACME' }],
        courses: [{ id: courseA, title: 'Kurs A', starts_at: null }],
        candidates: [{ id: userId, name: 'Ada', reference: 'REF-1' }],
        writable: true,
        detail: {
          id: progId,
          organisation_id: orgId,
          title: 'Onboarding',
          description: '',
          sequential: true,
          version: 1,
          archived: false,
          manage: true,
          can_manage_path_exceptions: true,
          can_read_grades: true,
          can_write: true,
          can_edit: true,
          steps: [{ course_id: courseA, title: 'Kurs A' }],
          path_rules: { '2': { mode: 'all', positions: [1] } },
          curriculum: null,
          progress: {
            completed: 0,
            total: 1,
            completed_at: null,
            steps: [
              {
                course_id: courseA,
                title: 'Kurs A',
                state: 'ready',
                receipt_id: null,
                prerequisite_exception: null,
                can_open: false,
              },
            ],
          },
          learner_name: null,
          organisation_name: 'ACME',
          classes: [],
          roster: [],
        },
      },
    ])
    const dir = await loadLearningPrograms(ctx, { programId: progId })
    expect(dir.programs[0]?.title).toBe('Onboarding')
    expect(dir.detail?.progress?.steps[0]?.state).toBe('ready')
    expect(rpc).toHaveBeenCalledWith('learning_programs', {
      p_program_id: progId,
      p_organisation_id: null,
      p_search: null,
    })
  })

  it('calls save, enrol, start, rules, exceptions, and report RPCs with exact parameter names', async () => {
    const { ctx, rpc } = makeFixture([
      progId,
      null,
      null,
      [
        {
          class_id: orgId,
          class_name: 'Q1',
          participants: 5,
          participants_completed: 2,
          module_slots: 10,
          modules_completed: 4,
        },
      ],
      { grade_count: 1, mean_percent: 88.5, grades: [] },
      {
        more: false,
        rows: [
          { participant_id: userId, name: 'Ada', report: { grade_count: 0, mean_percent: null, grades: [] } },
        ],
      },
      null,
      2,
    ])
    expect(
      await saveLearningProgram(ctx, {
        programId: progId,
        organisationId: orgId,
        title: 'Track',
        description: 'Desc',
        sequential: true,
        courseIds: [courseA, courseB],
        archived: false,
        expectedVersion: 0,
      }),
    ).toBe(progId)
    await enrolLearningProgram(ctx, { programId: progId, userId, expectedVersion: 1 })
    await startLearningProgramCourse(ctx, { programId: progId, courseId: courseA })
    expect((await loadLearningProgramClassProgress(ctx, progId))[0]?.class_name).toBe('Q1')
    expect((await loadLearningProgramGradeReport(ctx, progId)).mean_percent).toBe(88.5)
    expect((await loadLearningProgramCohortGrades(ctx, progId, 'Ada', 0)).rows).toHaveLength(1)
    await setLearningProgramPrerequisite(ctx, {
      programId: progId,
      position: 2,
      mode: 'any',
      requires: [1],
      expectedVersion: 1,
    })
    expect(
      await setLearningProgramPathException(ctx, {
        programId: progId,
        participantId: userId,
        position: 2,
        active: true,
        reason: 'Vorerfahrung',
        expectedRevision: 0,
      }),
    ).toBe(2)
    expect(rpc).toHaveBeenCalledTimes(8)
  })
})
