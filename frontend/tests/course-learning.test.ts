import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import { readLearning, changeReview } from '../app/lib/course-learning'
import { markRegister, readRegister, registerChange } from '../app/lib/course-attendance'
import { recordEvidence, draftFor, draftValues, deliverySessionSchema } from '../app/lib/session-delivery'
import { allowedScopes, lessonDetail, signLesson } from '../app/lib/course-log'
import { changeReadiness, readReadiness } from '../app/lib/course-readiness'
import { changeClassroom, parseWorkspace } from '../app/lib/course-workspace'
import {
  readStudio,
  changeStudio,
  curriculum,
  lessonText,
  plainLesson,
  paragraphs,
  type Studio,
} from '../app/lib/course-studio'
import { readInstallation, parseInstallation } from '../app/lib/installation'
import { readTimetable, shiftDay } from '../app/lib/academy-timetable'
import { attemptQuiz, issueCompletion } from '../app/lib/course-quiz'
import { attachRegister } from '../app/lib/course-attachment'
import { readGrades, changeGrade, readHistory, courseGradePolicySchema } from '../app/lib/course-gradebook'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const run = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const id = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const slot = { id, starts_at: '2024-06-07T08:00:12Z', ends_at: '2024-06-07T10:00:14Z', can_check_in: false }
const access = {
  teacher: true,
  manager: false,
  client: false,
  learner: false,
  staff: true,
  lms_enabled: true,
}
const base = {
  id: run,
  lms_enabled: true,
  access,
  resources: [],
  sessions: [slot],
  feedback: null,
  notebook: { body: '', version: 7 },
  ended: true,
}
const room = parseWorkspace(base, run)
const row = {
  user_id: actor,
  name: 'Beispiel',
  status: 'absent' as const,
  version: 2,
  arrival_at: null,
  departure_at: null,
  note: '',
}
const data = {
  session_id: id,
  starts_at: slot.starts_at,
  ends_at: slot.ends_at,
  time_zone: 'UTC',
  rows: [row],
  history: [],
  evidence: [],
}
const form = { status: 'excused', arrival: '', departure: '', reason: 'Korrektur', note: '' }
const lesson = {
  course_run_id: run,
  session_id: id,
  scheduled_start: slot.starts_at,
  scheduled_end: slot.ends_at,
  time_zone: 'UTC',
  lecturer_name: 'Test',
  title: 'Kurs',
  can_sign: true,
  signed: null,
  history: [],
  expected_revision: 2,
}
function fixture() {
  const session = { access_token: 'local', user: { id: actor } } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const abortSignal = vi.fn()
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  return {
    ctx: {
      session,
      client,
      signal: new AbortController().signal,
      run,
      config: { supabaseUrl: '', supabasePublishableKey: '' },
    },
    getSession,
    abortSignal,
    rpc,
  }
}
it('stops at installation capability when learning is disabled', async () => {
  const { ctx, abortSignal, rpc } = fixture()
  abortSignal.mockResolvedValue({ data: { edition: 'internal', lms_available: false } })
  expect(await readLearning(ctx, '')).toBeNull()
  expect(rpc).toHaveBeenCalledTimes(1)
})
it('refuses other sessions, shifted times, duplicate users and learner-only roster reads', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const learner = parseWorkspace(
    { ...base, access: { ...access, staff: false, teacher: false, learner: true } },
    run,
  )
  await expect(readRegister(ctx, learner, id)).rejects.toThrow('denied')
  await expect(readRegister(ctx, room, run)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  for (const change of [{ session_id: run }, { starts_at: slot.ends_at }, { rows: [row, row] }]) {
    abortSignal.mockResolvedValueOnce({ data: { ...data, ...change } })
    await expect(readRegister(ctx, room, id)).rejects.toThrow('mismatch')
  }
})
it('keeps register updates on one version and rejects ambiguous receipts', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  expect(() => registerChange(data, row, { ...form, reason: ' ' })).toThrow()
  expect(() =>
    registerChange(data, row, { ...form, status: 'present', arrival: '2026-03-05T12:30' }),
  ).toThrow()
  abortSignal.mockResolvedValueOnce({ data: { status: 'excused', version: 2, minutes: 0 } })
  await expect(markRegister(ctx, room, id, data, row, form)).rejects.toThrow()
  expect(rpc).toHaveBeenCalledWith(
    'save_course_session_attendance',
    expect.objectContaining({
      p_session_id: id,
      p_run_id: run,
      p_user_id: actor,
      p_expected_version: 2,
      p_arrival_at: null,
      p_departure_at: null,
    }),
  )
})
it('keeps notes private to their version, hides small groups and requires ended course feedback', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const learner = parseWorkspace(
    { ...base, ended: false, access: { ...access, staff: false, teacher: false, learner: true } },
    run,
  )
  expect(
    parseWorkspace({ ...base, feedback_summary: { count: 2, average: 4, comments: ['hidden'] } }, run)
      .summary,
  ).toBeNull()
  await expect(changeClassroom(ctx, learner, { kind: 'feedback', rating: 5, comment: '' })).rejects.toThrow(
    'denied',
  )
  await expect(changeClassroom(ctx, room, { kind: 'feedback', rating: 4, comment: '' })).rejects.toThrow(
    'denied',
  )
  expect(rpc).not.toHaveBeenCalled()
  abortSignal.mockResolvedValueOnce({ data: { saved: true, id: null } })
  await changeClassroom(ctx, room, { kind: 'notebook', body: 'Notiz' })
  expect(rpc).toHaveBeenCalledWith('course_workspace_action', {
    p_run_id: run,
    p_expected_version: 7,
    p_action: 'notebook',
    p_payload: { body: 'Notiz' },
  })
})
it('pins the exact signed interval and requires a current teacher and matching revision', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  expect(allowedScopes(['client'], ['finance.manage'], false)).toEqual(['customer'])
  expect(allowedScopes(['senior_lecturer'], ['finance.manage'], true)).toEqual(['management', 'own'])
  await expect(signLesson(ctx, { ...lesson, can_sign: false }, 'A', 'B')).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  abortSignal.mockResolvedValueOnce({ data: { ...lesson, session_id: run } })
  await expect(lessonDetail(ctx, id)).rejects.toThrow('mismatch')
  abortSignal.mockResolvedValueOnce({
    data: { ...lesson, signed_at: slot.ends_at, revision: 2, topic: 'A', description: 'B' },
  })
  await expect(signLesson(ctx, lesson, 'A', 'B')).rejects.toThrow('unconfirmed')
  expect(rpc).toHaveBeenLastCalledWith(
    'sign_course_lesson_log',
    expect.objectContaining({
      p_expected_revision: 2,
      p_expected_start: slot.starts_at,
      p_expected_end: slot.ends_at,
    }),
  )
})
it('retains seconds on an unchanged session and restricts review and submission states', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const item = deliverySessionSchema.parse({
    ...lesson,
    claim_id: actor,
    job_id: actor,
    status: 'missing',
    version: 0,
    scheduled_minutes: 120,
    actual_minutes: 0,
    draft: null,
    submission: null,
    invoice_id: null,
    can_edit: true,
    can_review: false,
    can_customer_confirm: false,
    customer_confirmed: false,
  })
  const form = draftValues(item)
  const draft = draftFor(item, form)
  expect(draft.actual_start).toBe(slot.starts_at)
  expect(() => draftFor(item, { ...form, outcome: 'cancelled' })).toThrow('notes')
  await expect(recordEvidence(ctx, item, { kind: 'confirm', note: '' })).rejects.toThrow('denied')
  await expect(recordEvidence(ctx, item, { kind: 'submit' })).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  abortSignal.mockResolvedValueOnce({ data: { ...item, draft, version: 1, status: 'draft' } })
  await recordEvidence(ctx, item, { kind: 'draft', draft })
  expect(rpc).toHaveBeenCalledWith(
    'save_delivery_draft',
    expect.objectContaining({ p_session_id: id, p_expected_version: 0, p_payload: draft }),
  )
})
it('uses the last withdrawn review version and refuses to withdraw twice', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const course = {
    course_run_id: run,
    lecturer_id: id,
    title: 'Kurs',
    lecturer_name: 'Name',
    ends_at: slot.ends_at,
    review: { id: run, rating: 3, comment: '', version: 6, hidden: false, deleted: true },
  }
  await expect(changeReview(ctx, course, { kind: 'withdraw' })).rejects.toThrow('denied')
  abortSignal.mockResolvedValueOnce({ data: run })
  await changeReview(ctx, course, { kind: 'save', rating: 4, comment: '' })
  expect(rpc).toHaveBeenCalledWith(
    'submit_course_review',
    expect.objectContaining({ p_version: 6, p_lecturer_id: id, p_course_run_id: run }),
  )
})
it('prevents acting on another actor’s readiness receipt and a changed session', async () => {
  const { ctx, abortSignal, rpc, getSession } = fixture()
  const item = {
    id: run,
    title: 'Test',
    starts_at: slot.starts_at,
    ends_at: slot.ends_at,
    time_zone: 'UTC',
    organisation_name: null,
    as_of: slot.ends_at,
    status: 'ready',
    percentage: 100,
    completed_count: 1,
    applicable_count: 1,
    checks: [],
    delivery_type: 'online',
    venue: '',
    meeting_url: '',
    can_manage: false,
    can_acknowledge: true,
    settings: {
      version: 0,
      materials_required: false,
      customer_required: false,
      contact_required: false,
      agreement_required: false,
      instructions_required: true,
      instructions: 'Bitte prüfen',
      instruction_version: 5,
      meeting_url: '',
      preparation_deadline: null,
      sessions_confirmed: true,
    },
    tasks: [],
    lecturers: [{ id, display_name: 'Test', acknowledged: false }],
    responsible_people: [],
    documents: [],
    jobs: [],
  }
  abortSignal.mockResolvedValue({ data: [item] })
  await expect(readReadiness(ctx, id)).rejects.toThrow('denied')
  const course = await readReadiness(ctx, run)
  await expect(changeReadiness(ctx, course, { kind: 'instructions' })).rejects.toThrow('denied')
  getSession.mockResolvedValue({ data: { session: null } })
  await expect(readReadiness(ctx, run)).rejects.toThrow()
  expect(rpc).toHaveBeenCalledTimes(2)
})
const config = { installationId: run, installationEdition: 'customer-managed' }
const installation = {
  edition: 'customer-managed',
  installation_id: run,
  licence_status: 'active',
  marketplace_available: false,
  company_premium_switch_available: false,
}
it('denies edition drift, another installation, missing licence, marketplace and revoked portal proof', async () => {
  const { ctx, abortSignal, rpc } = fixture()
  for (const change of [
    { edition: 'internal' },
    { installation_id: id },
    { licence_status: 'expired' },
    { marketplace_available: true },
    { company_premium_switch_available: true },
  ])
    expect(() => parseInstallation(config, { ...installation, ...change })).toThrow('denied')
  abortSignal.mockResolvedValueOnce({ data: installation }).mockResolvedValueOnce({ data: false })
  await expect(readInstallation(ctx, config)).rejects.toThrow('denied')
  expect(rpc).toHaveBeenLastCalledWith('portal_access', {})
})
it('uses academy-only actions and fails closed during grace', async () => {
  const { ctx, abortSignal, rpc } = fixture()
  const flags = parseInstallation(config, installation)
  const grace = parseInstallation(config, { ...installation, licence_status: 'grace' })
  const notebook = { kind: 'notebook' as const, body: 'Test' }
  await expect(
    changeClassroom({ ...ctx, installation: grace }, parseWorkspace(base, run, grace), notebook),
  ).rejects.toThrow('denied')
  await expect(markRegister(ctx, parseWorkspace(base, run, grace), id, data, row, form)).rejects.toThrow(
    'denied',
  )
  expect(rpc).not.toHaveBeenCalled()
  abortSignal.mockResolvedValueOnce({ data: { saved: true, id: null } })
  await changeClassroom({ ...ctx, installation: flags }, parseWorkspace(base, run, flags), notebook)
  expect(rpc).toHaveBeenCalledWith(
    'academy_learning_action',
    expect.objectContaining({ p_expected_version: 7, p_run_id: run }),
  )
})
it('bounds academy timetable dates and rejects rows from another window', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const p_from = '2024-01-01'
  await expect(readTimetable(ctx, { p_from, p_until: shiftDay(p_from, 31) })).rejects.toThrow()
  expect(rpc).not.toHaveBeenCalled()
  abortSignal.mockResolvedValueOnce({
    data: {
      rows: [
        {
          session_id: id,
          course_run_id: run,
          course_title: 'Test',
          starts_at: slot.starts_at,
          ends_at: slot.ends_at,
          time_zone: 'UTC',
          local_day: '2024-06-07',
          venue: '',
          delivery_type: 'online',
        },
      ],
      next: null,
    },
  })
  await expect(readTimetable(ctx, { p_from, p_until: shiftDay(p_from, 30) })).rejects.toThrow('mismatch')
})
const quiz = {
  published: true,
  version: 3,
  attempts: 1,
  max_attempts: 2,
  pass_percent: 70,
  passed: false,
  last_score: 0,
  questions: [{ prompt: 'Ein Beispiel?', options: ['A', 'B'] }],
  draft: { request_id: id, revision: 2, answers: [0] },
}
const participant = parseWorkspace(
  { ...base, access: { ...access, staff: false, teacher: false, learner: true }, quiz },
  run,
)
it('binds quiz drafts to the draw and allows submission only for the last saved answers', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  await expect(
    attemptQuiz(ctx, participant, { kind: 'submit', data: { ...quiz.draft, answers: [1] } }),
  ).rejects.toThrow('unsaved')
  await expect(
    attemptQuiz(ctx, participant, { kind: 'save', data: { ...quiz.draft, request_id: actor } }),
  ).rejects.toThrow('stale')
  await expect(
    attemptQuiz(ctx, participant, { kind: 'save', data: { ...quiz.draft, answers: [2] } }),
  ).rejects.toThrow('stale')
  expect(rpc).not.toHaveBeenCalled()
  abortSignal.mockResolvedValueOnce({ data: 3 })
  await attemptQuiz(ctx, participant, { kind: 'save', data: { ...quiz.draft, answers: [1] } })
  expect(rpc).toHaveBeenLastCalledWith('save_course_quiz_draft', {
    p_run_id: run,
    p_attempt_number: 2,
    p_quiz_version: 3,
    p_request_id: id,
    p_expected_revision: 2,
    p_answers: [1],
  })
  abortSignal.mockResolvedValueOnce({ data: { id, score: 100, passed: true } })
  await attemptQuiz(ctx, participant, { kind: 'submit', data: quiz.draft })
  expect(rpc).toHaveBeenLastCalledWith('course_workspace_action', {
    p_run_id: run,
    p_action: 'quiz_attempt',
    p_expected_version: 3,
    p_payload: { answers: [0], request_id: id },
  })
})
it('checks server completion before issuing any certificate', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  abortSignal.mockResolvedValueOnce({
    data: {
      enrolment_completed: true,
      session_count: 2,
      ended_count: 1,
      verified_count: 1,
      ends_at: null,
      quiz_version: 3,
      quiz_passed: false,
      reverify_required: false,
      rule_version: 1,
      state: 'pending',
    },
  })
  await expect(issueCompletion(ctx, participant)).rejects.toThrow('denied')
  expect(rpc).toHaveBeenCalledTimes(1)
  expect(rpc).toHaveBeenCalledWith('course_completion_status', { p_run_id: run, p_user_id: null })
})
it('pins the clean attachment version and rejects a different evidence receipt', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const entry = {
    file: new File(['pdf'], 'liste.pdf', { type: 'application/pdf' }),
    version: actor,
    key: run,
  }
  abortSignal.mockResolvedValueOnce({ data: { id, version_id: run } })
  await expect(attachRegister(ctx, room, data, entry)).rejects.toThrow()
  expect(rpc).toHaveBeenCalledWith('attach_course_session_evidence', {
    p_run_id: run,
    p_session_id: id,
    p_version_id: actor,
  })
})
const published = {
  revision: 2,
  attempt_id: id,
  quiz_version: 4,
  score: 75,
  passed: true,
  policy_version: 3,
  grade_percent: 75,
  grade_label: null,
  corrected: false,
  published_at: slot.ends_at,
}
const gradebook = {
  can_manage: true,
  policy: { version: 3, scheme: 'percentage', bands: [], created_at: slot.starts_at },
  learners: [
    {
      user_id: actor,
      name: 'Beispiel',
      status: 'completed',
      best_attempt: { id, quiz_version: 4, score: 75, passed: true, created_at: slot.starts_at },
      preview: { grade_percent: 75, grade_label: null },
      grade: published,
    },
  ],
  own_grade: null,
  total: 1,
  offset: 0,
  limit: 20,
}
it('denies privileged grade projections and peer history to participants', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  abortSignal.mockResolvedValueOnce({ data: gradebook })
  await expect(readGrades(ctx, participant, 0)).rejects.toThrow('denied')
  await expect(readHistory(ctx, participant, id, null)).rejects.toThrow('denied')
  expect(rpc).toHaveBeenCalledTimes(1)
})
it('requires valid unique thresholds and a reviewed grade, attempted score, reason and policy revision', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  expect(
    courseGradePolicySchema.safeParse({
      scheme: 'bands',
      bands: [
        { minimum: 0, label: 'A' },
        { minimum: 0, label: 'B' },
      ],
    }).success,
  ).toBe(false)
  abortSignal.mockResolvedValueOnce({ data: gradebook })
  const book = await readGrades(ctx, room, 0)
  await expect(changeGrade(ctx, room, book, { kind: 'publish', user: actor, reason: '' })).rejects.toThrow()
  await expect(
    changeGrade(ctx, room, book, { kind: 'correct', user: actor, reason: 'Korrektur', value: '101' }),
  ).rejects.toThrow('invalid')
  expect(rpc).toHaveBeenCalledTimes(1)
  abortSignal.mockResolvedValueOnce({ data: { revision: 3 } })
  await changeGrade(ctx, room, book, { kind: 'publish', user: actor, reason: 'Neuer Versuch' })
  expect(rpc).toHaveBeenLastCalledWith('course_workspace_action', {
    p_run_id: run,
    p_expected_version: 3,
    p_action: 'gradebook_publish',
    p_payload: { attempt_id: id, user_id: actor, reason: 'Neuer Versuch', expected_revision: 2 },
  })
})
const content = {
  modules: [
    {
      id,
      title: 'Übung',
      description: 'Kapitel 1',
      lessons: [
        {
          id: actor,
          title: 'Einstieg',
          objectives: 'Grundlagen',
          duration_minutes: 15,
          body: paragraphs('Zeile 1\nZeile 2'),
        },
      ],
    },
  ],
}
const studio: Studio = {
  can_edit: true,
  published_version: 1,
  published_content: content,
  published_at: slot.ends_at,
  draft_version: 2,
  draft_content: content,
  draft_base_version: 1,
  versions: [{ version: 1, module_count: 1, published_at: slot.ends_at }],
}
it('keeps multiline text, archived lessons and formatting intact and rejects duplicate IDs', () => {
  const text = 'Erster Absatz\n\nZweiter Absatz\n'
  expect(lessonText(paragraphs(text))).toBe(text)
  expect(plainLesson({ type: 'doc', content: [{ type: 'heading', attrs: { level: 2 }, content: [] }] })).toBe(
    false,
  )
  expect(curriculum.safeParse({ modules: [...content.modules, ...content.modules] }).success).toBe(false)
})
it('protects unpublished lessons, review locks and exact publication receipts', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  abortSignal.mockResolvedValueOnce({ data: studio })
  await expect(readStudio(ctx, participant)).rejects.toThrow('denied')
  const requested = { ...studio, review: { state: 'requested' as const, publish_at: null } }
  await expect(changeStudio(ctx, room, requested, { kind: 'publish' })).rejects.toThrow('denied')
  await expect(changeStudio(ctx, room, requested, { kind: 'approve_review' })).rejects.toThrow('denied')
  await expect(changeStudio(ctx, room, requested, { kind: 'save_draft', content })).rejects.toThrow('denied')
  expect(rpc).toHaveBeenCalledTimes(1)
  abortSignal.mockResolvedValueOnce({ data: studio })
  await expect(changeStudio(ctx, room, studio, { kind: 'publish' })).rejects.toThrow('unconfirmed')
  expect(rpc).toHaveBeenLastCalledWith('course_content_action', {
    p_run_id: run,
    p_action: 'publish',
    p_payload: { published_version: 1, draft_version: 2 },
  })
})
