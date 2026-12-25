/** Standalone schemas shared by the browser and the API explorer generator. */
import { z } from 'zod'
import { safeRandomUuid } from './random-uuid'

const time = z.iso.datetime({ offset: true })
export const signedLessonSchema = z.object({
  revision: z.number().int().positive(),
  lecturer_name: z.string(),
  scheduled_start: time,
  scheduled_end: time,
  time_zone: z.string(),
  topic: z.string(),
  description: z.string(),
  signed_at: time,
})
export const lessonLogItemSchema = z.object({
  session_id: z.uuid(),
  course_run_id: z.uuid(),
  title: z.string(),
  lecturer_name: z.string(),
  scheduled_start: time,
  scheduled_end: time,
  time_zone: z.string(),
  can_sign: z.boolean(),
  expected_revision: z.number().int().nonnegative().nullable(),
  signed: signedLessonSchema.nullable(),
  history: z.array(signedLessonSchema),
})
export const lessonLogPageSchema = z.object({
  items: z.array(lessonLogItemSchema),
  has_more: z.boolean(),
})

export type LessonLogItem = z.infer<typeof lessonLogItemSchema>
export type SignedLesson = z.infer<typeof signedLessonSchema>
export const lessonLogScopes = ['own', 'management', 'customer'] as const
export type LessonLogScope = (typeof lessonLogScopes)[number]

import type { TemplateContext } from './template-library'
import { courseRpc } from './course-request'
import { deliveryPageSchema } from './session-delivery'
export type LessonCursor = Pick<LessonLogItem, 'session_id' | 'scheduled_start'>
export function allowedScopes(roles: readonly string[], permissions: readonly string[], evidence: boolean) {
  const scopes: LessonLogScope[] = []
  if (roles.some((role) => role === 'lecturer' || role === 'senior_lecturer')) scopes.push('own')
  if (roles.includes('client')) scopes.push('customer')
  if (permissions.includes('courses.manage') || (evidence && permissions.includes('finance.manage'))) {
    if (evidence) scopes.unshift('management')
    else scopes.push('management')
  }
  return scopes
}
export async function lessonPage(
  ctx: TemplateContext,
  evidence: boolean,
  scope: LessonLogScope,
  before?: LessonCursor,
  run?: string,
) {
  const args = {
    p_scope: scope,
    p_before_at: before?.scheduled_start ?? null,
    p_before_id: before?.session_id ?? null,
    p_limit: 25,
  }
  const page = evidence
    ? deliveryPageSchema.parse(await courseRpc(ctx, 'delivery_sessions', args))
    : lessonLogPageSchema.parse(
        await courseRpc(ctx, 'course_lesson_log_list', {
          ...args,
          p_course_run_id: run ? z.uuid().parse(run) : null,
        }),
      )
  if (
    page.items.length > 25 ||
    (page.has_more && !page.items.length) ||
    new Set(page.items.map((row) => row.session_id)).size !== page.items.length ||
    page.items.some(
      (row) => row.session_id === before?.session_id || (!evidence && run && row.course_run_id !== run),
    )
  )
    throw new Error('mismatch')
  return page
}
export async function lessonDetail(ctx: TemplateContext, id: string) {
  const item = lessonLogItemSchema.parse(
    await courseRpc(ctx, 'course_lesson_log_detail', { p_session_id: z.uuid().parse(id) }),
  )
  if (item.session_id !== id) throw new Error('mismatch')
  return item
}
export async function signLesson(
  ctx: TemplateContext,
  item: LessonLogItem,
  topic: string,
  description: string,
) {
  if (!item.can_sign || item.expected_revision === null) throw new Error('denied')
  const args = {
    p_session_id: item.session_id,
    p_expected_revision: item.expected_revision,
    p_expected_start: item.scheduled_start,
    p_expected_end: item.scheduled_end,
    p_topic: z.string().trim().min(1).max(200).parse(topic),
    p_description: z.string().trim().min(1).max(4000).parse(description),
    p_request_id: safeRandomUuid(),
  }
  const receipt = signedLessonSchema.parse(await courseRpc(ctx, 'sign_course_lesson_log', args))
  if (
    receipt.revision !== item.expected_revision + 1 ||
    Date.parse(receipt.scheduled_start) !== Date.parse(item.scheduled_start) ||
    Date.parse(receipt.scheduled_end) !== Date.parse(item.scheduled_end) ||
    receipt.topic !== args.p_topic ||
    receipt.description !== args.p_description
  )
    throw new Error('unconfirmed')
}
