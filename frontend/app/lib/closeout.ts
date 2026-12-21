import { z } from 'zod'
import {
  courseCloseoutKind,
  courseCloseoutRequest,
  courseCloseoutResponse,
  courseCloseoutFollowupSchema,
  trainingEscalationDetailSchema,
  overviewSchema,
} from '../../shared/operations/course-closeout-schema'
import { scopedRpc, type RequestContext } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
export type Review = z.infer<typeof courseCloseoutResponse>
export type Followups = z.infer<typeof overviewSchema>
export type Kind = z.infer<typeof courseCloseoutKind>
export type Task = z.infer<typeof courseCloseoutFollowupSchema> & { description?: string }
export const kindLabels = { attendance: 'Anwesenheit', grade: 'Bewertung', submission: 'Abgabe' }
export const states = { open: 'Offen', doing: 'In Bearbeitung', done: 'Erledigt', cancelled: 'Abgebrochen' }
export const actions = {
  open: 'Wieder öffnen',
  doing: 'In Bearbeitung nehmen',
  done: 'Als erledigt markieren',
}
export function taskScope(query: Record<string, unknown>, lms: boolean) {
  const escalation = 'escalation' in query
  const id = z.uuid().safeParse(escalation ? query.escalation : query.task).data
  if ((!id || !escalation) && !lms) return null
  return { id, escalation }
}
export async function listFollowups(ctx: RequestContext, cursor: Followups['next_cursor']) {
  const page = overviewSchema.parse(
    await scopedRpc(ctx, 'course_closeout_followups', {
      p_limit: 30,
      p_before_at: cursor?.at ?? null,
      p_before_id: cursor?.id ?? null,
    }),
  )
  if (cursor && page.next_cursor?.id === cursor.id && page.next_cursor.at === cursor.at)
    throw new Error('cursor')
  return page
}
export async function readTask(ctx: RequestContext, id: string, escalation: boolean) {
  const schema = escalation ? trainingEscalationDetailSchema : courseCloseoutFollowupSchema
  return schema.parse(
    await scopedRpc(ctx, escalation ? 'training_escalation_detail' : 'course_closeout_followup', {
      p_task_id: z.uuid().parse(id),
    }),
  )
}
export async function updateTask(
  ctx: RequestContext,
  id: string,
  escalation: boolean,
  task: Task,
  state: keyof typeof actions,
) {
  if (!task.can_update || task.state === state || !Object.hasOwn(actions, state)) throw new Error('denied')
  const data = await scopedRpc(
    ctx,
    escalation ? 'set_training_escalation_state' : 'set_course_closeout_followup_state',
    { p_task_id: z.uuid().parse(id), p_state: state, p_version: task.version },
  )
  const saved = (escalation ? trainingEscalationDetailSchema : courseCloseoutFollowupSchema).parse(data)
  if (saved.version <= task.version || saved.state !== state || saved.course_run_id !== task.course_run_id)
    throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  return saved
}
export function outstanding(review: Review) {
  return courseCloseoutKind.options.filter((kind) => review.items.some((i) => i.kind === kind))
}
export async function reviewCourse(ctx: RequestContext, run: string) {
  if (!ctx.permissions.includes('courses.manage')) throw new Error('denied')
  return courseCloseoutResponse.parse(
    await scopedRpc(ctx, 'course_closeout', { p_course_run_id: z.uuid().parse(run) }),
  )
}
export async function closeCourse(
  ctx: RequestContext,
  run: string,
  review: Review,
  choices: Partial<Record<Kind, string>>,
) {
  if (!ctx.permissions.includes('courses.manage') || !review.can_close || review.confirmed_at)
    throw new Error('denied')
  const kinds = outstanding(review)
  if (kinds.some((kind) => !review.staff.some((person) => person.id === choices[kind])))
    throw new Error('assignee')
  const payload = courseCloseoutRequest.parse({
    p_course_run_id: run,
    p_review_token: review.review_token,
    p_assignees: Object.fromEntries(kinds.map((kind) => [kind, choices[kind]])),
  })
  const saved = courseCloseoutResponse.parse(await scopedRpc(ctx, 'confirm_course_closeout', payload))
  if (!saved.confirmed_at) throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  return saved
}
