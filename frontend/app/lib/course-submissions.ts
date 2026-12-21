import { z } from 'zod'
import { courseSubmissionPage, type CourseSubmissionEntry } from '../../shared/courses/course-submission-schema'
import { courseRpc } from './course-request'
import { downloadCourseDocument } from './document-download'
import { uploadDocument } from './document-upload'
import type { TemplateContext } from './template-library'
import type { CourseWorkspace, WorkspaceContext } from './course-workspace'

export type { CourseSubmissionEntry }
export type CourseSubmissionProjection = z.infer<typeof courseSubmissionPage>

export async function readCourseSubmissions(
  ctx: TemplateContext,
  room: CourseWorkspace,
  after: string | null = null,
) {
  if (!room.lms || !(room.access.staff || room.access.learner || (!room.academy && room.access.client)))
    throw new Error('denied')
  const page = courseSubmissionPage.parse(
    await courseRpc(ctx, 'course_submissions', {
      p_run_id: room.id,
      p_after: after ? z.uuid().parse(after) : null,
    }),
  )
  if (new Set(page.entries.map((entry) => entry.version_id)).size !== page.entries.length)
    throw new Error('scope')
  return page
}

export async function setCourseSubmissionsEnabled(
  ctx: TemplateContext,
  room: CourseWorkspace,
  enabled: boolean,
) {
  if (!room.writable || !room.lms || !(room.access.manager || room.access.client))
    throw new Error('denied')
  const value = z.boolean().parse(enabled)
  const result = await courseRpc(ctx, 'set_course_submissions', {
    p_run_id: room.id,
    p_enabled: value,
  })
  return z.literal(value).parse(result)
}

export async function uploadCourseSubmissionFile(
  ctx: WorkspaceContext,
  room: CourseWorkspace,
  file: File,
  clientId: string,
) {
  if (ctx.run !== room.id || !room.writable || !room.lms || !room.access.learner)
    throw new Error('denied')
  const uploaded = await uploadDocument(
    ctx.client,
    ctx.session,
    ctx.config,
    {
      scope: 'course-submission',
      kind: 'participant_submission',
      runId: room.id,
    },
    file,
    clientId,
    ctx.signal,
  )
  return uploaded.current_version_id
}

export async function withdrawCourseSubmission(
  ctx: TemplateContext,
  room: CourseWorkspace,
  versionId: string,
) {
  if (!room.writable || !room.lms) throw new Error('denied')
  const result = await courseRpc(ctx, 'withdraw_course_submission', {
    p_run_id: room.id,
    p_version_id: z.uuid().parse(versionId),
  })
  return z.literal(true).parse(result)
}

export async function downloadCourseSubmission(
  ctx: WorkspaceContext,
  room: CourseWorkspace,
  entry: Pick<CourseSubmissionEntry, 'version_id' | 'name'>,
) {
  return downloadCourseDocument({
    ...ctx,
    courseDocument: {
      kind: 'participant_submission',
      id: room.id,
      version_id: z.uuid().parse(entry.version_id),
    },
    name: entry.name,
  })
}
