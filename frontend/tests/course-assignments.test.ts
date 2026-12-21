import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  assignmentRequest,
  eligibleImportAttempts,
  importAssignmentReviews,
  isRevisionConflict,
  parseReviewImport,
  readAssignments,
  reviewFields,
  reviewImportCsvTemplate,
  taskFields,
  taskPayload,
  uploadAssignmentSubmission,
  writeAssignment,
  type Projection,
  type Task,
} from '../app/lib/course-assignments'
import { parseWorkspace } from '../app/lib/course-workspace'

describe('course assignment editor', () => {
  it('converts the deadline from the course time zone and preserves rubric levels', () => {
    const fields = taskFields('Europe/Berlin')
    fields.title = 'Projektaufgabe'
    fields.instructions = 'Erstelle eine Auswertung.'
    fields.due_at = '2027-01-18T10:00'
    fields.rubric[0]!.label = 'Auswertung'
    fields.rubric[0]!.levels[0]!.label = 'Teilweise'
    fields.rubric[0]!.levels[1]!.label = 'Vollständig'
    const result = taskPayload(fields, 'Europe/Berlin')
    expect(result.due_at).toBe('2027-01-18T09:00:00.000Z')
    expect(result.rubric[0]?.levels.map((level) => level.points)).toEqual([0, 1])
  })

  it('rejects repeated rubric scores', () => {
    const fields = taskFields('Europe/Berlin')
    fields.title = 'Projektaufgabe'
    fields.instructions = 'Erstelle eine Auswertung.'
    fields.due_at = '2027-01-18T10:00'
    fields.rubric[0]!.label = 'Auswertung'
    fields.rubric[0]!.levels[0]!.label = 'Teilweise'
    fields.rubric[0]!.levels[1]!.label = 'Vollständig'
    fields.rubric[0]!.levels[1]!.points = 0
    expect(() => taskPayload(fields, 'Europe/Berlin')).toThrow()
  })
})

const actor = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const learner = '53efe02c-35e5-4db4-bfa7-72b168d53a53'
const withdrawn = '53efe02c-35e5-4db4-bfa7-72b168d53a54'
const run = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const assignmentId = 'a1000000-0000-4000-8000-000000000001'
const teamId = 'b1000000-0000-4000-8000-000000000001'
const attemptId = 'c1000000-0000-4000-8000-000000000001'
const attemptTwoId = 'c1000000-0000-4000-8000-000000000002'
const fileVersionId = 'd1000000-0000-4000-8000-000000000001'
const docId = 'e1000000-0000-4000-8000-000000000001'
const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'local' }

const baseRubric = [
  {
    label: 'Inhalt',
    levels: [
      { label: 'Offen', points: 0 },
      { label: 'Solide', points: 2 },
      { label: 'Stark', points: 4 },
    ],
  },
]

const overrideRubric = [
  {
    label: 'Teamleistung',
    levels: [
      { label: 'Offen', points: 0 },
      { label: 'Erfüllt', points: 5 },
    ],
  },
]

const futureDue = '2099-05-01T10:00:00.000Z'
const laterDue = '2099-05-10T10:00:00.000Z'

const baseTask: Task = {
  assignment_id: assignmentId,
  title: 'Praxisaufgabe',
  instructions: 'Kurzfassung einreichen',
  due_at: futureDue,
  max_attempts: 2,
  rubric: baseRubric,
  version: 2,
  published_version: 2,
  can_submit: true,
  effective_due_at: futureDue,
  extensions: [{ user_id: learner, version: 1, due_at: laterDue }],
  teams: [
    {
      id: teamId,
      title: 'Team Alpha',
      due_at: null,
      version: 3,
      locked: true,
      max_attempts: 2,
      rubric: null,
      member_ids: [withdrawn],
    },
  ],
  attempts: [
    {
      id: attemptId,
      user_id: withdrawn,
      display_name: 'Ehemalige Person',
      team_title: 'Team Alpha',
      attempt_no: 1,
      file_version_id: fileVersionId,
      file_name: 'abgabe.pdf',
      submitted_at: '2026-03-01T10:00:00.000Z',
      rubric: baseRubric,
      rubric_version: 2,
      import_eligible: false,
      review: null,
    },
    {
      id: attemptTwoId,
      user_id: learner,
      display_name: 'Aktive Person',
      team_title: null,
      attempt_no: 1,
      file_version_id: fileVersionId,
      file_name: 'entwurf.pdf',
      submitted_at: '2026-03-02T10:00:00.000Z',
      rubric: baseRubric,
      rubric_version: 2,
      import_eligible: true,
      review: {
        version: 1,
        state: 'draft',
        scores: [2],
        feedback: 'Zwischenstand',
        private_note: 'Intern',
      },
    },
  ],
}

const baseProjection: Projection = {
  can_manage: true,
  assignments: [{ id: assignmentId, title: baseTask.title, due_at: futureDue, published_version: 2 }],
  detail: baseTask,
}

function makeRoom(
  overrides?: Partial<{ staff: boolean; manager: boolean; client: boolean; learner: boolean }>,
) {
  const access = {
    teacher: false,
    manager: overrides?.manager ?? true,
    client: overrides?.client ?? false,
    learner: overrides?.learner ?? false,
    staff: overrides?.staff ?? true,
    lms_enabled: true,
  }
  return parseWorkspace(
    {
      id: run,
      lms_enabled: true,
      access,
      resources: [],
      roster: [{ user_id: learner, name: 'Aktive Person', status: 'enrolled' }],
      time_zone: 'Europe/Berlin',
    },
    run,
  )
}

function fixture(rpcData: unknown = { id: assignmentId }) {
  const session = { access_token: 'tok', user: { id: actor } } as Session
  const abortSignal = vi.fn().mockResolvedValue({ data: rpcData })
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
  } as unknown as SupabaseClient
  const ctx = { run, client, session, config, signal: new AbortController().signal }
  return { ctx, rpc, abortSignal }
}

afterEach(() => vi.unstubAllGlobals())

describe('course assignments contracts', () => {
  it('allows updating metadata and rubric on locked teams when members are unchanged, but blocks member changes and removal', () => {
    const room = makeRoom()
    const request = assignmentRequest(room, baseProjection, actor, {
      action: 'save_team',
      payload: {
        team_id: teamId,
        title: 'Team Alpha Neu',
        due_at: laterDue,
        member_ids: [withdrawn],
        max_attempts: 4,
        rubric: overrideRubric,
      },
    })
    expect(request.p_action).toBe('save_team')
    expect(request.p_expected_version).toBe(3)
    expect(request.p_payload).toMatchObject({
      title: 'Team Alpha Neu',
      due_at: laterDue,
      max_attempts: 4,
      rubric: overrideRubric,
    })

    expect(() =>
      assignmentRequest(room, baseProjection, actor, {
        action: 'save_team',
        payload: {
          team_id: teamId,
          title: 'Team Alpha',
          due_at: null,
          member_ids: [learner],
          max_attempts: 2,
          rubric: null,
        },
      }),
    ).toThrow('locked')

    expect(() =>
      assignmentRequest(room, baseProjection, actor, {
        action: 'remove_team',
        id: teamId,
      }),
    ).toThrow('locked')
  })

  it('allows manual review even when attempt.import_eligible is false, while blocking self-review', () => {
    const room = makeRoom()
    const attempt = baseTask.attempts[0]!
    expect(attempt.import_eligible).toBe(false)
    const req = assignmentRequest(room, baseProjection, actor, {
      action: 'review',
      attempt: attempt.id,
      fields: { ...reviewFields(attempt), scores: ['4'], feedback: 'Sehr gut', state: 'released' },
    })
    expect(req.p_action).toBe('review')
    expect(req.p_expected_version).toBe(0)
    expect(req.p_payload).toEqual({
      attempt_id: attempt.id,
      scores: [4],
      feedback: 'Sehr gut',
      private_note: '',
      state: 'released',
    })
    expect(() =>
      assignmentRequest(room, baseProjection, withdrawn, {
        action: 'review',
        attempt: attempt.id,
        fields: { ...reviewFields(attempt), scores: ['4'], state: 'draft' },
      }),
    ).toThrow('denied')
  })

  it('restricts company editor to planning actions only', () => {
    const companyRoom = makeRoom({ staff: false, manager: false, client: true, learner: false })
    expect(
      assignmentRequest(companyRoom, baseProjection, actor, {
        action: 'save',
        id: assignmentId,
        payload: taskPayload(taskFields('Europe/Berlin', baseTask), 'Europe/Berlin', baseTask),
      }).p_action,
    ).toBe('save')
    expect(assignmentRequest(companyRoom, baseProjection, actor, { action: 'publish' }).p_action).toBe(
      'publish',
    )
    expect(() =>
      assignmentRequest(companyRoom, baseProjection, actor, {
        action: 'remove_team',
        id: teamId,
      }),
    ).toThrow('denied')
    expect(() =>
      assignmentRequest(companyRoom, baseProjection, actor, {
        action: 'import_reviews',
        rows: [{ attempt_id: attemptTwoId, rubric_version: 2, review_version: 1, scores: [4] }],
      }),
    ).toThrow('denied')
  })

  it('parses CSV and JSON bulk review imports and sends import_reviews with expected_version 0', async () => {
    const room = makeRoom()
    const { ctx, rpc } = fixture({ id: assignmentId, imported: 1 })
    expect(eligibleImportAttempts(baseTask, actor).map((a) => a.id)).toEqual([attemptTwoId])
    const template = reviewImportCsvTemplate(run, baseTask, actor)
    expect(template).toContain(attemptTwoId)
    expect(template).not.toContain(attemptId)

    const updatedCsv = template.replace(/,2$/, ',4')
    const parsedCsv = parseReviewImport(updatedCsv, run, baseTask, actor)
    expect(parsedCsv).toEqual([
      { attempt_id: attemptTwoId, rubric_version: 2, review_version: 1, scores: [4] },
    ])

    const parsedJson = parseReviewImport(JSON.stringify({ rows: parsedCsv }), run, baseTask, actor)
    expect(parsedJson).toEqual(parsedCsv)

    expect(() =>
      parseReviewImport(
        JSON.stringify([{ attempt_id: attemptId, rubric_version: 2, review_version: 0, scores: [2] }]),
        run,
        baseTask,
        actor,
      ),
    ).toThrow('import')

    expect(await importAssignmentReviews(ctx, room, baseProjection, parsedCsv)).toEqual({
      id: assignmentId,
      imported: 1,
    })
    expect(rpc).toHaveBeenCalledWith('course_assignment_action', {
      p_run_id: run,
      p_assignment_id: assignmentId,
      p_action: 'import_reviews',
      p_payload: { rows: parsedCsv },
      p_expected_version: 0,
    })
  })

  it('reads deep-linked assignments, detects PT409 conflicts, and uploads assignment submissions', async () => {
    const learnerRoom = makeRoom({ staff: false, manager: false, client: false, learner: true })
    const { ctx, rpc, abortSignal } = fixture(baseProjection)
    expect(
      (await readAssignments(ctx, learnerRoom, assignmentId.toUpperCase(), 0)).detail?.assignment_id,
    ).toBe(assignmentId)
    expect(rpc).toHaveBeenCalledWith('course_assignments', {
      p_run_id: run,
      p_assignment_id: assignmentId,
      p_offset: 0,
    })
    expect(isRevisionConflict({ code: 'PT409' })).toBe(true)
    expect(isRevisionConflict({ message: 'revision_conflict' })).toBe(true)
    expect(isRevisionConflict({ code: '42501' })).toBe(false)

    const send = vi.fn().mockResolvedValue(
      Response.json({
        document: {
          id: docId,
          current_version_id: fileVersionId,
          status: 'clean',
          owner_id: actor,
          uploaded_by: actor,
          scope: 'personal',
          kind: 'participant_submission',
        },
      }),
    )
    vi.stubGlobal('fetch', send)
    const file = new File(['abc'], 'abgabe.pdf', { type: 'application/pdf' })
    expect(await uploadAssignmentSubmission(ctx, learnerRoom, assignmentId, file, docId)).toBe(fileVersionId)
    expect(String(send.mock.calls[0]![0])).toContain('?mode=assignment-submission')
    const form = send.mock.calls[0]![1].body as FormData
    expect(Array.from(form.keys()).sort()).toEqual(['assignment_id', 'client_id', 'course_run_id', 'file'])

    abortSignal.mockResolvedValueOnce({ data: { id: fileVersionId } })
    expect(
      await writeAssignment(
        ctx,
        learnerRoom,
        { ...baseProjection, can_manage: false },
        { action: 'submit', version: fileVersionId },
      ),
    ).toBe(fileVersionId)
  })
})
