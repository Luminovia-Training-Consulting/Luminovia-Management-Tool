import { z } from 'zod'
import type { TemplateContext } from './template-library'
import type { CourseReadiness } from './course-readiness'
import type { CourseWorkspace, WorkspaceContext } from './course-workspace'
import { courseRpc } from './course-request'
import { uploadDocument } from './document-upload'
import type { AttendanceRegister } from './course-attendance'
export type CourseAttachment = { file: File; key: string; version?: string }
type AttachmentContext = TemplateContext & Pick<WorkspaceContext, 'config'>
async function scan(ctx: AttachmentContext, entry: CourseAttachment, academySession?: string) {
  if (!entry.version) {
    const uploaded = await uploadDocument(
      ctx.client,
      ctx.session,
      ctx.config,
      academySession
        ? { scope: 'academy-attendance', kind: 'material', targetId: academySession }
        : { scope: 'personal', kind: 'material' },
      entry.file,
      entry.key,
      ctx.signal,
    )
    ctx.signal.throwIfAborted()
    entry.version = uploaded.current_version_id
  }
  return z.uuid().parse(entry.version)
}
export async function uploadOutline(
  ctx: AttachmentContext,
  course: CourseReadiness,
  entry: CourseAttachment,
) {
  const plan = course.teaching_outlines?.find(
    (row) => row.lecturer_id === ctx.session.user.id && row.can_upload,
  )
  if (!plan) throw new Error('denied')
  const version = await scan(ctx, entry)
  return z.literal(plan.revision + 1).parse(
    await courseRpc(ctx, 'save_course_teaching_outline', {
      p_run_id: course.id,
      p_version_id: version,
      p_expected_revision: plan.revision,
    }),
  )
}
export async function attachRegister(
  ctx: AttachmentContext,
  room: CourseWorkspace,
  data: AttendanceRegister,
  entry: CourseAttachment,
) {
  const slot = room.registerSessions.find((row) => row.id === data.session_id)
  if (
    !room.writable ||
    !room.lms ||
    !slot ||
    Date.parse(slot.starts_at) !== Date.parse(data.starts_at) ||
    Date.parse(slot.ends_at) !== Date.parse(data.ends_at) ||
    entry.file.type !== 'application/pdf' ||
    !entry.file.name.toLowerCase().endsWith('.pdf')
  )
    throw new Error('denied')
  const version = await scan(ctx, entry, room.academy ? slot.id : undefined)
  return z.object({ id: z.uuid(), version_id: z.literal(version) }).parse(
    await courseRpc(ctx, 'attach_course_session_evidence', {
      p_run_id: room.id,
      p_session_id: slot.id,
      p_version_id: version,
    }),
  )
}
