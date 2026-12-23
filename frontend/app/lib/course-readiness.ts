/** Readiness wire shapes shared by the browser and the internal OpenAPI contract. */
import { z } from 'zod'
import { hasControlChars } from '../../shared/text/control-chars.ts'

const instant = z.string().datetime({ offset: true })
export const readinessReceiptSchema = z.string().uuid()
const uuid = readinessReceiptSchema
// Keep direct links local and reject backslashes, whitespace and control characters.
const localPath = z
  .string()
  .regex(/^\/(?!\/)[^\\\s]*$/)
  .refine((value) => !hasControlChars(value))
const requirementFlags = {
  materials_required: z.boolean(),
  customer_required: z.boolean(),
  contact_required: z.boolean(),
  agreement_required: z.boolean(),
  instructions_required: z.boolean(),
}
const instructions = z.string().max(20000)
const readinessMeetingUrl = z
  .string()
  .trim()
  .max(2000)
  .regex(/^$|^https:\/\/[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?(?::[0-9]{1,5})?(?:[/?#][^\s<>"\\]*)?$/)
  .describe(
    'An HTTPS URL without credentials and with an optional port from 1 to 65535. An empty string clears the override.',
  )
const clearedInstant = z.union([instant, z.literal(''), z.null()])

export const readinessSettingsInputSchema = z.strictObject({
  ...requirementFlags,
  instructions,
  meeting_url: readinessMeetingUrl,
  preparation_deadline: clearedInstant,
})
export const readinessTaskInputSchema = z.strictObject({
  title: z.string().trim().min(1).max(500),
  responsible_user_id: uuid,
  required: z.boolean(),
  due_at: clearedInstant,
  archived: z.boolean(),
})

const readinessSettingsSchema = z.object({
  version: z.number().int().nonnegative(),
  ...requirementFlags,
  instructions,
  instruction_version: z.number().int().positive(),
  meeting_url: z.string(),
  preparation_deadline: instant.nullable(),
  sessions_confirmed: z.boolean(),
})
const readinessTaskStatusSchema = z.enum(['prepared', 'open', 'cancelled'])
export type ReadinessTaskStatus = z.infer<typeof readinessTaskStatusSchema>

const readinessTaskSchema = z.object({
  id: uuid,
  title: z.string(),
  required: z.boolean(),
  responsible_user_id: uuid,
  responsible_name: z.string(),
  due_at: instant.nullable(),
  completed_at: instant.nullable(),
  archived_at: instant.nullable().optional(),
  status: readinessTaskStatusSchema.optional(),
  version: z.number().int().positive(),
  can_complete: z.boolean(),
})
const readinessCheckCode = z.enum([
  'lecturer',
  'agreement',
  'qualification',
  'materials',
  'delivery',
  'customer',
  'contact',
  'sessions',
  'instructions',
  'access',
  'teaching_outline',
  'exam',
  'tasks',
])
const readinessResponsible = z.enum(['management', 'company', 'lecturer', 'assignee'])

/** Small dashboard projection for one own confirmed assignment and its next check. */
export const dashboardNextCoursePreparationSchema = z
  .object({
    id: uuid,
    step: z.object({ code: readinessCheckCode, responsible: readinessResponsible }).nullable(),
  })
  .nullable()

const readinessSchema = z.object({
  id: uuid,
  title: z.string(),
  organisation_name: z.string().nullable(),
  time_zone: z.string(),
  delivery_type: z.enum(['online', 'onsite']),
  venue: z.string(),
  meeting_url: z.string(),
  starts_at: instant.nullable(),
  ends_at: instant.nullable(),
  status: z.enum(['ready', 'attention_required', 'blocked', 'completed']),
  percentage: z.number().min(0).max(100),
  applicable_count: z.number().int().positive(),
  completed_count: z.number().int().nonnegative(),
  can_manage: z.boolean(),
  can_acknowledge: z.boolean(),
  company_platform: z.boolean().optional(),
  company_preparation: z.boolean().optional(),
  effective_deadline: instant.nullable().optional(),
  staffed: z.boolean().optional(),
  access_checks: z
    .array(
      z.object({
        id: uuid,
        display_name: z.string(),
        access_key: z
          .string()
          .regex(/^[0-9a-f]{32}$/)
          .nullable(),
        prepared: z.boolean(),
      }),
    )
    .optional(),
  prepared_days: z
    .array(
      z.object({
        lecturer_id: uuid,
        display_name: z.string(),
        day: z.string().date(),
        schedule_key: z.string().regex(/^[0-9a-f]{32}$/),
        prepared: z.boolean(),
      }),
    )
    .optional(),
  teaching_outlines: z
    .array(
      z.object({
        lecturer_id: uuid,
        display_name: z.string(),
        revision: z.number().int().nonnegative(),
        can_upload: z.boolean(),
        document: z.object({ version_id: uuid, name: z.string() }).nullable(),
      }),
    )
    .optional(),
  exam_decision: z
    .object({
      version: z.number().int().nonnegative(),
      state: z.enum(['undecided', 'required', 'prepared', 'none']),
      can_confirm_none: z.boolean(),
    })
    .nullish(),
  exam_preparation: z
    .object({
      version: z.number().int().nonnegative(),
      lecturers: z.array(z.object({ id: uuid, display_name: z.string(), prepared: z.boolean() })),
    })
    .nullish(),
  settings: readinessSettingsSchema,
  checks: z.array(
    z.object({
      code: readinessCheckCode,
      applicable: z.boolean(),
      complete: z.boolean(),
      blocking: z.boolean(),
      responsible: readinessResponsible,
      href: localPath.nullable(),
    }),
  ),
  tasks: z.array(readinessTaskSchema),
  lecturers: z.array(z.object({ id: uuid, display_name: z.string(), acknowledged: z.boolean() })),
  responsible_people: z.array(
    z.object({
      id: uuid,
      display_name: z.string(),
      acknowledged: z.boolean().optional(),
    }),
  ),
  documents: z.array(z.object({ id: uuid, name: z.string(), job_id: uuid })),
  jobs: z.array(z.object({ id: uuid, title: z.string() })),
  as_of: instant,
})
export type CourseReadiness = z.infer<typeof readinessSchema>
export type TeachingOutline = NonNullable<CourseReadiness['teaching_outlines']>[number]
export type ReadinessTask = z.infer<typeof readinessTaskSchema>
export type ReadinessSettings = z.infer<typeof readinessSettingsSchema>
export const readinessListSchema = z.array(readinessSchema).max(250)

/** Review cards need progress and due dates, without the detail's private records. */
const readinessOverviewItem = readinessSchema
  .pick({
    id: true,
    title: true,
    organisation_name: true,
    time_zone: true,
    starts_at: true,
    ends_at: true,
    as_of: true,
    status: true,
    percentage: true,
    completed_count: true,
    applicable_count: true,
  })
  .extend({
    preparation_deadline: instant.nullable(),
    is_mine: z.boolean(),
    checks: z.array(
      z.object({
        code: readinessCheckCode,
        applicable: z.boolean(),
        complete: z.boolean(),
        responsible: readinessResponsible,
      }),
    ),
  })
  .strict()
export type ReadinessOverviewItem = z.infer<typeof readinessOverviewItem>
export const readinessOverviewSchema = z.array(readinessOverviewItem).max(250)
export const courseCardReadinessLimit = 24
const courseCardReadinessSchema = readinessSchema.pick({
  id: true,
  title: true,
  percentage: true,
  completed_count: true,
  applicable_count: true,
})
export type CourseCardReadiness = z.infer<typeof courseCardReadinessSchema>
export const courseCardReadinessListSchema = z.array(courseCardReadinessSchema).max(courseCardReadinessLimit)

export type SettingsInput = z.infer<typeof readinessSettingsInputSchema>
export type TaskInput = z.infer<typeof readinessTaskInputSchema>

/** Keep older server responses readable during rollout while displaying only current course-start requirements. */
export function isCourseStartCheck(code: string) {
  return (
    code === 'delivery' ||
    code === 'instructions' ||
    code === 'sessions' ||
    code === 'contact' ||
    code === 'access' ||
    code === 'teaching_outline' ||
    code === 'exam'
  )
}

import type { TemplateContext } from './template-library'
import { courseRpc } from './course-request'
import { meetingHref } from './agenda-command'
export const progressLabels = {
  ready: 'Bereit',
  attention_required: 'In Vorbereitung',
  blocked: 'Blockiert',
  completed: 'Abgeschlossen',
}
export const checkLabels = {
  lecturer: 'Lehrkraft',
  agreement: 'Vertrag',
  qualification: 'Qualifikation',
  materials: 'Materialien',
  delivery: 'Ort und Zugang',
  customer: 'Firma',
  contact: 'Ansprechperson',
  sessions: 'Termine',
  instructions: 'Hinweise',
  access: 'Zugangstest',
  teaching_outline: 'Unterrichtsplan',
  exam: 'Prüfung',
  tasks: 'Aufgaben',
}
export async function readinessOverview(ctx: TemplateContext, past: boolean) {
  return readinessOverviewSchema.parse(
    await courseRpc(ctx, 'course_readiness_overview', { p_include_past: past }),
  )
}
export async function readReadiness(ctx: TemplateContext, id: string) {
  const rows = readinessListSchema.parse(
    await courseRpc(ctx, 'course_readiness', { p_course_run_id: uuid.parse(id) }),
  )
  if (rows.length !== 1 || rows[0]?.id !== id) throw new Error('denied')
  return rows[0]
}
export function taskStatus(
  task: Pick<ReadinessTask, 'status' | 'archived_at' | 'completed_at'>,
): ReadinessTaskStatus {
  if (task.status) return task.status
  if (task.archived_at) return 'cancelled'
  return task.completed_at ? 'prepared' : 'open'
}
export type ReadinessChange =
  | { kind: 'settings'; settings: SettingsInput }
  | { kind: 'task'; id: string; status?: ReadinessTaskStatus }
  | { kind: 'access'; lecturerId?: string; prepared?: boolean }
  | { kind: 'instructions'; confirmed?: boolean }
  | { kind: 'sessions' | 'noExam' | 'prepareExam' }
  | { kind: 'day'; day: string; lecturerId?: string; prepared?: boolean }
  | { kind: 'assign'; task: TaskInput }
export async function changeReadiness(ctx: TemplateContext, row: CourseReadiness, action: ReadinessChange) {
  const actor = ctx.session.user.id
  const common = { p_course_run_id: row.id, p_request_id: crypto.randomUUID() }
  const versioned = { ...common, p_expected_version: row.settings.version }
  const sendReadinessRpc = async (name: string, args: Record<string, unknown>) =>
    uuid.parse(await courseRpc(ctx, name, args))
  if (action.kind === 'settings' && row.can_manage) {
    const payload = readinessSettingsInputSchema.parse(action.settings)
    if (payload.meeting_url && !meetingHref(payload.meeting_url)) throw new Error('invalid_url')
    return sendReadinessRpc('save_readiness_settings', { ...versioned, p_payload: payload })
  }
  if (
    action.kind === 'assign' &&
    row.can_manage &&
    row.responsible_people.some((person) => person.id === action.task.responsible_user_id) &&
    !action.task.archived
  ) {
    return sendReadinessRpc('save_readiness_task', {
      ...common,
      p_expected_version: 0,
      p_task_id: null,
      p_payload: readinessTaskInputSchema.parse(action.task),
    })
  }
  if (
    action.kind === 'instructions' &&
    row.can_acknowledge &&
    row.lecturers.some((person) => person.id === actor)
  ) {
    const confirmed = action.confirmed ?? true
    if (confirmed && !row.settings.instructions.trim()) throw new Error('denied')
    return sendReadinessRpc('acknowledge_course_instructions', {
      ...common,
      p_instruction_version: row.settings.instruction_version,
      p_confirmed: confirmed,
    })
  }
  if (
    action.kind === 'sessions' &&
    row.can_manage &&
    row.staffed &&
    row.starts_at &&
    row.checks.some((check) => check.code === 'sessions' && check.applicable && !check.complete)
  ) {
    return sendReadinessRpc('confirm_course_sessions', versioned)
  }
  if (action.kind === 'task') {
    const task = row.tasks.find((item) => item.id === action.id && item.can_complete)
    if (task) {
      const current = taskStatus(task)
      const nextStatus: ReadinessTaskStatus = action.status ?? (current === 'prepared' ? 'open' : 'prepared')
      return sendReadinessRpc('complete_readiness_task', {
        p_task_id: task.id,
        p_completed: nextStatus === 'prepared',
        p_status: nextStatus,
        p_expected_version: task.version,
        p_request_id: common.p_request_id,
      })
    }
  }
  if (action.kind === 'access') {
    const targetId = action.lecturerId ?? actor
    const access = row.access_checks?.find((item) => item.id === targetId)
    if (access?.access_key && (access.id === actor || row.can_manage))
      return sendReadinessRpc('set_course_access_prepared', {
        p_run_id: row.id,
        p_access_key: access.access_key,
        p_prepared: action.prepared ?? !access.prepared,
        ...(access.id !== actor ? { p_lecturer_id: access.id } : {}),
      })
  }
  if (action.kind === 'day') {
    const targetId = action.lecturerId ?? actor
    const day = row.prepared_days?.find((item) => item.lecturer_id === targetId && item.day === action.day)
    if (day && (day.lecturer_id === actor || row.can_manage))
      return courseRpc(ctx, 'mark_course_day_prepared', {
        p_run_id: row.id,
        p_day: day.day,
        p_schedule_key: day.schedule_key,
        p_prepared: action.prepared ?? !day.prepared,
        ...(day.lecturer_id !== actor ? { p_lecturer_id: day.lecturer_id } : {}),
      })
  }
  if (action.kind === 'noExam' && row.exam_decision?.can_confirm_none)
    return z
      .int()
      .positive()
      .parse(
        await courseRpc(ctx, 'confirm_course_without_exam', {
          p_run_id: row.id,
          p_expected_version: row.exam_decision.version,
        }),
      )
  if (
    action.kind === 'prepareExam' &&
    row.exam_decision &&
    (row.exam_decision.state === 'required' || row.exam_decision.state === 'undecided')
  )
    return z
      .int()
      .positive()
      .parse(
        await courseRpc(ctx, 'mark_course_exam_prepared', {
          p_run_id: row.id,
          p_version: row.exam_decision.version,
        }),
      )
  throw new Error('denied')
}
