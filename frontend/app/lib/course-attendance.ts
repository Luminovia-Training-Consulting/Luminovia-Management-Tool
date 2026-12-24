/** DTOs shared by the exact-session register and its OpenAPI projections. */
import { z } from 'zod'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })
const version = z.number().int().nonnegative()
const minutes = z.number().int().nonnegative()
const note = z.string().max(1000)
const status = z.enum(['present', 'absent', 'excused'])

export const attendanceStatuses = status.options
export const maxAttendanceImportRows = 200
export const attendanceImportRowSchema = z.strictObject({
  user_id: uuid,
  status,
  arrival_at: instant.nullable(),
  departure_at: instant.nullable(),
  note,
  reason: z.string().max(500),
  expected_version: version,
})
export const attendanceImportReceiptSchema = z.strictObject({
  saved: z.number().int().min(1).max(maxAttendanceImportRows),
})
export type AttendanceImportRow = z.infer<typeof attendanceImportRowSchema>

/** A retained snapshot predating the session register has the original six fields. */
const priorAttendance = {
  session_id: uuid,
  user_id: uuid,
  state: z.enum(['reported', 'attended', 'absent']),
  minutes,
  version: version.min(1),
  updated_at: instant,
}

const registerDetails = {
  arrival_at: instant.nullable(),
  departure_at: instant.nullable(),
  staff_note: note,
}

// PostgreSQL serializes an unpopulated composite row with null fields.
// Both the original composite and the expanded register composite are retained.
const empty = z.null()
const emptyPriorAttendance = {
  session_id: empty,
  user_id: empty,
  state: empty,
  minutes: empty,
  version: empty,
  updated_at: empty,
}

/** A legacy verification stores only state and minutes. Session-register writes
 * additionally preserve the exact status, times and staff note. */
const verifiedAttendance = { state: z.enum(['attended', 'absent']), minutes }
const attendanceAudit = {
  id: uuid,
  user_id: uuid,
  old_state: z
    .union([
      z.strictObject(priorAttendance),
      z.strictObject({
        ...priorAttendance,
        ...registerDetails,
        register_status: status.nullable(),
      }),
      z.strictObject(emptyPriorAttendance),
      z.strictObject({
        ...emptyPriorAttendance,
        register_status: empty,
        arrival_at: empty,
        departure_at: empty,
        staff_note: empty,
      }),
    ])
    .nullable(),
  new_state: z.union([
    z.strictObject(verifiedAttendance),
    z.strictObject({
      ...verifiedAttendance,
      ...registerDetails,
      register_status: status,
    }),
  ]),
  reason: z.string().min(3).max(500),
  created_at: instant,
}

/** The course-wide staff projection identifies the session but omits the actor. */
export const workspaceAttendanceHistorySchema = z.array(
  z.strictObject({ ...attendanceAudit, session_id: uuid }),
)

const attendanceRowSchema = z.strictObject({
  user_id: uuid,
  name: z.string(),
  status: status.nullable(),
  arrival_at: instant.nullable(),
  departure_at: instant.nullable(),
  note,
  version,
})

const attendanceEvidence = z.strictObject({
  id: uuid,
  resource_id: uuid,
  version_id: uuid,
  name: z.string(),
  attached_at: instant,
})

/** The register covers one exact session, so history identifies the correction actor. */
export const attendanceRegisterSchema = z.strictObject({
  session_id: uuid,
  starts_at: instant,
  ends_at: instant,
  time_zone: z.string(),
  rows: z.array(attendanceRowSchema),
  evidence: z.array(attendanceEvidence),
  history: z.array(z.strictObject({ ...attendanceAudit, actor_id: uuid })),
})

export const academyAttendanceRegisterSchema = attendanceRegisterSchema.extend({
  evidence: z.array(attendanceEvidence.extend({ resource_id: z.null() })),
})

export type AttendanceStatus = z.infer<typeof status>
export type AttendanceRow = z.infer<typeof attendanceRowSchema>
export type AttendanceRegister =
  | z.infer<typeof attendanceRegisterSchema>
  | z.infer<typeof academyAttendanceRegisterSchema>
import type { TemplateContext } from './template-library'
import type { CourseWorkspace } from './course-workspace'
import { courseRpc } from './course-request'
import { changedTime } from './course-clock'
function selected(room: CourseWorkspace, id: string) {
  const item = room.registerSessions.find((row) => row.id === id)
  if (!item || !room.lms || !(room.access.manager || room.access.teacher || room.access.client))
    throw new Error('denied')
  return item
}
function match(room: CourseWorkspace, id: string, register: AttendanceRegister) {
  const item = selected(room, id)
  if (
    id !== register.session_id ||
    Date.parse(item.starts_at) !== Date.parse(register.starts_at) ||
    Date.parse(item.ends_at) !== Date.parse(register.ends_at) ||
    new Set(register.rows.map((row) => row.user_id)).size !== register.rows.length
  )
    throw new Error('mismatch')
}
export async function readRegister(ctx: TemplateContext, room: CourseWorkspace, id: string) {
  selected(room, id)
  const data = (room.academy ? academyAttendanceRegisterSchema : attendanceRegisterSchema).parse(
    await courseRpc(ctx, 'course_session_register', { p_run_id: room.id, p_session_id: id }),
  )
  match(room, id, data)
  return data
}
export type RegisterEdit = {
  status: string
  arrival: string
  departure: string
  note: string
  reason: string
}
export function registerChange(data: AttendanceRegister, row: AttendanceRow, form: RegisterEdit) {
  const present = form.status === 'present'
  const edit = attendanceImportRowSchema.parse({
    user_id: row.user_id,
    status: form.status,
    arrival_at: present ? changedTime(form.arrival, row.arrival_at) : null,
    departure_at: present ? changedTime(form.departure, row.departure_at) : null,
    note: form.note.trim(),
    reason: form.reason.trim(),
    expected_version: row.version,
  })
  const start = Date.parse(data.starts_at),
    end = Date.parse(data.ends_at)
  const arrival = edit.arrival_at ? Date.parse(edit.arrival_at) : start
  const departure = edit.departure_at ? Date.parse(edit.departure_at) : end
  if (
    !data.rows.includes(row) ||
    start > Date.now() ||
    arrival < start - 3600000 ||
    departure > end + 3600000 ||
    arrival > end ||
    departure < start ||
    departure < arrival ||
    (row.version > 0 && edit.reason.length < 3)
  )
    throw new Error('invalid')
  return edit
}
export async function markRegister(
  ctx: TemplateContext,
  room: CourseWorkspace,
  id: string,
  data: AttendanceRegister,
  row: AttendanceRow,
  form: RegisterEdit,
) {
  match(room, id, data)
  const edit = registerChange(data, row, form)
  if (!room.writable) throw new Error('denied')
  const result = await courseRpc(ctx, 'save_course_session_attendance', {
    p_run_id: room.id,
    p_session_id: id,
    p_user_id: row.user_id,
    p_status: edit.status,
    p_arrival_at: edit.arrival_at,
    p_departure_at: edit.departure_at,
    p_note: edit.note,
    p_reason: edit.reason,
    p_expected_version: row.version,
  })
  return z
    .object({ status: z.literal(edit.status), version: z.literal(row.version + 1), minutes })
    .parse(result)
}
