import { z } from 'zod'
import type { CourseWorkspace, WorkspaceContext } from './course-workspace'
import { courseRpc } from './course-request'
import { safeRandomUuid } from './random-uuid'
const source = z.object({
  title: z.string(),
  license: z.enum(['CC0-1.0', 'CC-BY-4.0']),
  authors: z.array(z.object({ name: z.string() })),
  source_url: z.string().nullable(),
  license_notice: z.string().nullable(),
  changes: z.array(z.object({ date: z.string(), author: z.string(), log: z.string() })),
})
const question = z.object({
  prompt: z.string(),
  options: z.array(z.string()).min(2).max(6),
  h5p_attribution: source.extend({ subcontent: source.optional() }).optional(),
})
const draft = z.object({
  request_id: z.uuid(),
  revision: z.int().nonnegative(),
  answers: z.array(z.int().nonnegative().nullable()).max(20),
})
export const quizSchema = z.object({
  version: z.int().nonnegative(),
  published: z.boolean(),
  pass_percent: z.int().min(0).max(100),
  max_attempts: z.int().positive(),
  attempts: z.int().nonnegative(),
  passed: z.boolean(),
  last_score: z.int().nullable(),
  pool: z.object({ draw_count: z.int().positive(), request_id: z.uuid().nullable() }).nullish(),
  draft: draft.nullish(),
  questions: z.array(question).max(20),
})
export type Quiz = z.infer<typeof quizSchema>
export type Answers = z.infer<typeof draft>
export type QuizAction = { kind: 'draw' } | { kind: 'save' | 'submit'; data: Answers }
export function initialDraft(quiz: Quiz): Answers {
  return (
    quiz.draft ?? {
      request_id: quiz.pool?.request_id ?? safeRandomUuid(),
      revision: 0,
      answers: quiz.questions.map(() => null),
    }
  )
}
function mayWrite(ctx: WorkspaceContext, room: CourseWorkspace) {
  return (
    ctx.run === room.id &&
    room.writable &&
    room.lms &&
    room.access.learner &&
    !room.access.staff &&
    ctx.installation?.writable !== false
  )
}
export async function attemptQuiz(ctx: WorkspaceContext, room: CourseWorkspace, action: QuizAction) {
  const quiz = room.quiz
  if (!mayWrite(ctx, room) || !quiz?.published || quiz.passed || quiz.attempts >= quiz.max_attempts)
    throw new Error('denied')
  const common = { p_run_id: room.id, p_quiz_version: quiz.version }
  const attempt = quiz.attempts + 1
  if (action.kind === 'draw') {
    if (!quiz.pool || quiz.pool.request_id || quiz.questions.length || quiz.draft) throw new Error('denied')
    return z
      .object({ request_id: z.uuid(), attempt_number: z.literal(attempt) })
      .parse(await courseRpc(ctx, 'start_course_quiz_pool', common))
  }
  const data = draft.parse(action.data)
  if (
    !quiz.questions.length ||
    data.answers.length !== quiz.questions.length ||
    data.answers.some(
      (answer, index) => answer !== null && answer >= (quiz.questions[index]?.options.length ?? 0),
    ) ||
    (quiz.pool && quiz.pool.request_id !== data.request_id) ||
    (quiz.draft && quiz.draft.request_id !== data.request_id) ||
    (quiz.draft?.revision ?? 0) !== data.revision
  )
    throw new Error('stale')
  if (action.kind === 'save') {
    const saved = await courseRpc(ctx, 'save_course_quiz_draft', {
      ...common,
      p_attempt_number: attempt,
      p_request_id: data.request_id,
      p_expected_revision: data.revision,
      p_answers: data.answers,
    })
    return z.literal(data.revision + 1).parse(saved)
  }
  if (
    !quiz.draft ||
    data.answers.some((answer, index) => answer === null || answer !== quiz.draft?.answers[index])
  )
    throw new Error('unsaved')
  const result = await courseRpc(ctx, room.academy ? 'academy_learning_action' : 'course_workspace_action', {
    p_run_id: room.id,
    p_action: 'quiz_attempt',
    p_expected_version: quiz.version,
    p_payload: { answers: data.answers, request_id: data.request_id },
  })
  return z.object({ id: z.uuid(), score: z.int().min(0).max(100), passed: z.boolean() }).parse(result)
}
const completion = z.object({
  enrolment_completed: z.boolean(),
  session_count: z.int().nonnegative(),
  ended_count: z.int().nonnegative(),
  verified_count: z.int().nonnegative(),
  ends_at: z.iso.datetime({ offset: true }).nullable(),
  quiz_version: z.int().nullable(),
  quiz_passed: z.boolean(),
  reverify_required: z.boolean(),
  rule_version: z.int(),
  state: z.enum(['pending', 'ready', 'issued']),
})
export type Completion = z.infer<typeof completion>
export async function readCompletion(ctx: WorkspaceContext, room: CourseWorkspace) {
  if (ctx.run !== room.id || !room.lms || !room.access.learner) throw new Error('denied')
  return completion.parse(
    await courseRpc(ctx, 'course_completion_status', { p_run_id: room.id, p_user_id: null }),
  )
}
export async function issueCompletion(ctx: WorkspaceContext, room: CourseWorkspace) {
  if (!mayWrite(ctx, room) || room.completion || (await readCompletion(ctx, room)).state !== 'ready')
    throw new Error('denied')
  return z.object({ id: z.uuid() }).parse(
    await courseRpc(ctx, room.academy ? 'academy_learning_action' : 'course_workspace_action', {
      p_run_id: room.id,
      p_action: 'completion_issue',
      p_payload: {},
      p_expected_version: 0,
    }),
  )
}
