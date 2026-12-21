import { z } from 'zod'
import type { TemplateContext } from './template-library'
import type { Installation } from './installation'
import { courseRpc } from './course-request'
import type { SlotDraft } from './course-planning'
import { validZone, validScheduleIntervals, zonedInstantForScheduleEdit } from '../../shared/courses/dates'
import type { CourseWorkspace } from './course-workspace'

const id = z.uuid()
const session = z.object({
  id,
  starts_at: z.iso.datetime({ offset: true }),
  ends_at: z.iso.datetime({ offset: true }),
})
const schedule = z.object({
  revision: z.int().positive(),
  time_zone: z.string().min(1),
  delivery_type: z.enum(['online', 'onsite']),
  venue: z.string().max(500),
  sessions: z.array(session).min(1).max(60),
})
const options = z.object({
  organisations: z.array(z.object({ id, name: z.string() })).max(50),
  templates: z.array(z.object({ id, title: z.string(), owner_organisation_id: id.nullish() })).max(50),
})
const seats = z.int().min(1).max(10000)
const published = z.object({ published: z.literal(true), capacity: seats })
const publication = z.discriminatedUnion('published', [
  published,
  z.object({ published: z.literal(false), capacity: z.null() }),
])
const instructor = z.object({ id, name: z.string(), assignment_id: id.nullable() })
export type Options = z.infer<typeof options>
export type Schedule = z.infer<typeof schedule>
export type ScheduleEdit = { zone: string; delivery: string; venue: string; slots: SlotDraft[] }

export type Candidate = z.infer<typeof instructor>
export type Publication = z.infer<typeof publication>
function manager(room: CourseWorkspace, write = false) {
  if (!room.academy || !room.access.manager || (write && !room.writable)) throw new Error('denied')
  return room.id
}
function active(flags: Installation) {
  if (!flags.academy || !flags.writable) throw new Error('denied')
}
export async function draftOptions(
  ctx: TemplateContext,
  flags: Installation,
  organisation: string,
  template: string,
) {
  active(flags)
  return options.nullable().parse(
    await courseRpc(ctx, 'academy_course_draft_options', {
      p_organisation_query: organisation.trim(),
      p_template_query: template.trim(),
    }),
  )
}
export function draftPayload(edit: ScheduleEdit, initial?: Schedule) {
  const zone = z.string().trim().min(1).max(80).parse(edit.zone)
  if (!validZone(zone)) throw new Error('zone')
  const rows = edit.slots.map(({ start, end, original }) => {
    const row = initial?.sessions.find((item) => item.id === original?.id)
    return {
      id: original?.id ?? null,
      starts_at: zonedInstantForScheduleEdit(start, zone, row?.starts_at, initial?.time_zone),
      ends_at: zonedInstantForScheduleEdit(end, zone, row?.ends_at, initial?.time_zone),
    }
  })
  if (!rows.length || rows.length > 60 || !validScheduleIntervals(rows)) throw new Error('invalid_time')
  const retained = rows.flatMap((row) => (row.id ? [row.id] : []))
  if (
    new Set(retained).size !== retained.length ||
    retained.some((key) => !initial?.sessions.some((item) => item.id === key))
  )
    throw new Error('denied')
  return {
    time_zone: zone,
    delivery_type: z.enum(['online', 'onsite']).parse(edit.delivery),
    venue: z.string().trim().max(500).parse(edit.venue),
    sessions: initial ? rows : rows.map(({ starts_at, ends_at }) => ({ starts_at, ends_at })),
  }
}
export async function readPublication(ctx: TemplateContext, room: CourseWorkspace) {
  return publication
    .nullable()
    .parse(await courseRpc(ctx, 'academy_course_publication', { p_course_id: manager(room) }))
}
export async function publish(
  ctx: TemplateContext,
  room: CourseWorkspace,
  current: Publication,
  capacity: number,
) {
  const args = { p_course_id: manager(room, true), p_capacity: seats.parse(capacity) }
  const result = published.parse(
    await (current.published
      ? courseRpc(ctx, 'academy_set_course_capacity', { ...args, p_expected_capacity: current.capacity })
      : courseRpc(ctx, 'academy_publish_course', args)),
  )
  if (result.capacity !== capacity) throw new Error('unconfirmed')
}
export async function readSchedule(ctx: TemplateContext, room: CourseWorkspace) {
  return schedule
    .nullable()
    .parse(await courseRpc(ctx, 'academy_draft_schedule', { p_course_id: manager(room, true) }))
}
export async function saveSchedule(
  ctx: TemplateContext,
  room: CourseWorkspace,
  initial: Schedule,
  edit: ScheduleEdit,
) {
  const result = schedule.parse(
    await courseRpc(ctx, 'academy_save_draft_schedule', {
      p_course_id: manager(room, true),
      p_expected_revision: initial.revision,
      p_payload: draftPayload(edit, initial),
    }),
  )
  if (result.revision <= initial.revision) throw new Error('unconfirmed')
}
export async function candidates(ctx: TemplateContext, room: CourseWorkspace, search: string) {
  return z.array(instructor).parse(
    await courseRpc(ctx, 'academy_course_instructor_candidates', {
      p_course_id: manager(room, true),
      p_search: search.trim(),
    }),
  )
}
export async function assign(
  ctx: TemplateContext,
  room: CourseWorkspace,
  rows: Candidate[],
  target: string,
  reason: string,
  request: string,
) {
  const row = rows.find((item) => item.id === target)
  if (!row) throw new Error('denied')
  const args = { p_course_id: manager(room, true), p_request_id: id.parse(request) }
  const result = row.assignment_id
    ? await courseRpc(ctx, 'academy_release_course_instructor', {
        ...args,
        p_claim_id: row.assignment_id,
        p_reason: z.string().trim().min(5).max(1000).parse(reason),
      })
    : await courseRpc(ctx, 'academy_assign_course_instructor', { ...args, p_instructor_id: row.id })
  z.object({ status: z.literal(row.assignment_id ? 'cancelled' : 'confirmed') }).parse(result)
}
