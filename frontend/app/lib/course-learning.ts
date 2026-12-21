import { z } from 'zod'

const instant = z.iso.datetime({ offset: true }).nullable()

export const courseDirectoryRequest = z.strictObject({
  p_after_starts_at: instant,
  p_after_id: z.uuid().nullable(),
  p_search: z.string().nullable(),
})

export const courseDirectoryPage = z.strictObject({
  items: z
    .array(
      z.strictObject({
        id: z.uuid(),
        title: z.string(),
        time_zone: z.string(),
        lms_enabled: z.boolean(),
        starts_at: instant,
        ends_at: instant,
        organisation_name: z.string().nullable(),
        instructor_names: z.array(z.string()),
        session_count: z.number().int().nonnegative(),
        elapsed_session_count: z.number().int().nonnegative(),
      }),
    )
    .max(40),
  next_cursor: z.strictObject({ at: instant, id: z.uuid() }).nullable(),
})
import { lmsAvailable } from './course-workspace'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'
export type LearningCursor = z.infer<typeof courseDirectoryPage>['next_cursor']
import type { Installation } from './installation'
export async function readLearning(
  ctx: TemplateContext,
  search: string,
  after: LearningCursor = null,
  installation?: Installation,
) {
  if (installation ? !installation.academy && !installation.lms : !(await lmsAvailable(ctx))) return null
  const data = courseDirectoryPage.parse(
    await courseRpc(
      ctx,
      'my_course_workspaces',
      courseDirectoryRequest.parse({
        p_after_id: after?.id ?? null,
        p_after_starts_at: after?.at ?? null,
        p_search: search.trim() || null,
      }),
    ),
  )
  if (
    new Set(data.items.map((row) => row.id)).size !== data.items.length ||
    (data.next_cursor && data.next_cursor.id === after?.id)
  )
    throw new Error('invalid_page')
  return data
}
const ownReview = z.object({
  course_run_id: z.uuid(),
  title: z.string(),
  lecturer_id: z.uuid(),
  lecturer_name: z.string(),
  ends_at: z.iso.datetime({ offset: true }),
  review: z
    .object({
      id: z.uuid(),
      rating: z.int(),
      comment: z.string(),
      version: z.int().nonnegative(),
      hidden: z.boolean(),
      moderation_reason: z.string().nullish(),
      deleted: z.boolean(),
    })
    .nullable(),
})
export type OwnReview = z.infer<typeof ownReview>
export async function readReviews(ctx: TemplateContext) {
  return ownReview.array().parse(await courseRpc(ctx, 'reviewable_courses'))
}
export type ReviewChange = { kind: 'save'; rating: number; comment: string } | { kind: 'withdraw' }
export async function changeReview(ctx: TemplateContext, row: OwnReview, change: ReviewChange) {
  const { review } = row
  if (change.kind === 'withdraw') {
    if (!review || review.deleted) throw new Error('denied')
    await courseRpc(ctx, 'delete_course_review', { p_review_id: review.id, p_version: review.version })
    return
  }
  const receipt = z.uuid().parse(
    await courseRpc(ctx, 'submit_course_review', {
      p_course_run_id: row.course_run_id,
      p_lecturer_id: row.lecturer_id,
      p_rating: z.int().min(1).max(5).parse(change.rating),
      p_comment: z.string().max(2000).parse(change.comment),
      p_version: review?.version ?? 0,
    }),
  )
  if (review && !review.deleted && review.id !== receipt) throw new Error('unconfirmed')
}
