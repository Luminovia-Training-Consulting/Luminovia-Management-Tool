import { z } from 'zod'
import { dateTime, zonedInstant } from '../../shared/courses/dates'
import { addCalendarDays, validZone } from '../../shared/courses/instants'
import { controlSchema, type ControlCenter } from '../../shared/operations/finance-schema'
import { courseStartInput, courseStartResponse } from '../../shared/operations/course-start-schema'
import {
  trainingControlSchema,
  trainingEscalationAssignees,
  trainingEscalationSchema,
  type TrainingIssue,
} from '../../shared/operations/training-control-schema'
import { requireAdminRoute, type AdminContext } from './admin'
import { getDateTimeFormatter } from './format-cache'
import { assertCurrent } from './portal-setup'
import { scopedRpc } from './scoped-rpc'
import { financeForecast, validForecast } from './finance-forecast'
export type { ControlCenter, TrainingIssue }
export type Period = { from: string; until: string }
export type Training = z.infer<typeof trainingControlSchema>
export type StartPlan = z.infer<typeof courseStartResponse>
export type Staff = z.infer<typeof trainingEscalationAssignees>
export type Filters = { organisation: string; topic: string }
export type Escalation = { assignee: string; reason: string; deadline: string }
export function defaultPeriod(zone: string): Period {
  const safeZone = validZone(zone) ? zone : 'UTC'
  const parts = getDateTimeFormatter('en-US', {
    timeZone: safeZone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(Date.now())
  let year = ''
  let month = ''
  let day = ''
  for (const part of parts) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
  }
  const today = `${year}-${month}-${day}`
  return { from: addCalendarDays(today, -30), until: addCalendarDays(today, 60) }
}
export function validPeriod(period: Period) {
  return (
    validForecast(period.from, period.until) &&
    Date.parse(period.until) - Date.parse(period.from) <= 93 * 86400000
  )
}
function periodArgs(ctx: AdminContext, period: Period) {
  requireAdminRoute(ctx, '/control-center')
  if (!validPeriod(period)) throw new Error('period')
  return { p_from: period.from, p_until: period.until }
}
export async function controlReport(ctx: AdminContext, period: Period) {
  const data = controlSchema.parse(await scopedRpc(ctx, 'control_center', periodArgs(ctx, period)))
  if (data.from !== period.from || data.until !== period.until) throw new Error('changed')
  return data
}
export function confirmedFinance(ctx: AdminContext, period: Period) {
  periodArgs(ctx, period)
  return financeForecast((name, args) => scopedRpc(ctx, name, args), period, 0, ctx.permissions, true)
}
export function queueGroups(report: ControlCenter, permissions: readonly string[]) {
  const date = (iso: string) => dateTime(iso, 'de', report.time_zone)
  const workspace = (id: string) => '/courses/' + id + '/workspace'
  return [
    {
      title: 'Offene Besetzungen',
      items: report.unstaffed.map((i) => ({
        title: i.title,
        detail: i.customer_name + ' · ' + date(i.starts_at) + ' · ' + i.open_positions + ' offen',
        to: '/jobs/' + i.id,
      })),
    },
    {
      title: 'Fehlende Dokumente',
      items: report.missing_documents.map((i) => ({
        title: i.title,
        detail: 'Auftragsunterlagen prüfen',
        to: '/jobs/' + i.id + '#job-documents',
      })),
    },
    {
      title: 'Absagen',
      items: report.cancellations.map((i) => ({
        title: i.title,
        detail: date(i.created_at),
        to: '/jobs/' + i.job_id,
      })),
    },
    {
      title: 'Überfällige Aufgaben',
      items: report.overdue_tasks.map((i) => ({
        title: i.title,
        detail: date(i.due_at),
        to: '/workbench?task=' + i.id,
      })),
    },
    {
      title: 'Auslaufende Verträge',
      items: report.contracts_expiring.map((i) => ({
        title: 'Vertrag bis ' + date(i.expires_at),
        detail: '',
        to: permissions.includes('contracts.manage') ? '/admin/contracts?user=' + i.user_id : '',
      })),
    },
    {
      title: 'Auslaufende Qualifikationen',
      items: report.qualifications_expiring.map((i) => ({
        title: i.label_de || i.label_en,
        detail: date(i.valid_until),
        to: '/people/' + i.user_id,
      })),
    },
    {
      title: 'Vorbereitung',
      items: report.preparation.map((i) => ({
        title: i.complete + ' von ' + i.total + ' erledigt',
        detail: i.customer_visible + ' für Kunden sichtbar',
        to: '/readiness/' + i.run_id,
      })),
    },
    {
      title: 'Kursqualität',
      items: report.quality.map((i) => ({
        title: i.responses + ' Rückmeldungen',
        detail: 'Durchschnitt ' + (i.average_rating?.toLocaleString('de') ?? '–'),
        to: workspace(i.run_id),
      })),
    },
  ]
}
function courses(ctx: AdminContext) {
  requireAdminRoute(ctx, '/control-center')
  if (!ctx.permissions.includes('courses.manage')) throw new Error('denied')
}
export async function courseStarts(ctx: AdminContext) {
  courses(ctx)
  return courseStartResponse.parse(await scopedRpc(ctx, 'course_start_planning', { p_course_run_id: null }))
}
export async function setStart(
  ctx: AdminContext,
  plan: StartPlan,
  run: string,
  owner: string,
  backup: string,
) {
  courses(ctx)
  const course = plan.items.find((c) => c.id === run)
  if (
    !plan.can_manage ||
    !course ||
    owner === backup ||
    [owner, ...(backup ? [backup] : [])].some((id) => !plan.staff.some((row) => row.id === id))
  )
    throw new Error('denied')
  const payload = courseStartInput.parse({
    p_course_run_id: run,
    p_version: course.version,
    p_responsible: owner,
    p_backup: backup || null,
  })
  await scopedRpc(ctx, 'set_course_start_responsibility', payload)
  await assertCurrent(ctx.client, ctx.session)
}
function filterArgs(filters: Filters) {
  return {
    p_organisation_id: filters.organisation ? z.uuid().parse(filters.organisation) : null,
    p_topic_id: filters.topic ? z.uuid().parse(filters.topic) : null,
  }
}
export async function trainingReport(ctx: AdminContext, period: Period, filters: Filters) {
  const args = { ...periodArgs(ctx, period), ...filterArgs(filters) }
  const courses = ctx.permissions.includes('courses.manage'),
    finance = ctx.permissions.includes('finance.gross.read')
  if (!courses && !finance) throw new Error('denied')
  const result = trainingControlSchema.parse(await scopedRpc(ctx, 'training_control_center', args))
  return {
    ...result,
    operations: courses ? result.operations : null,
    capacity: courses ? result.capacity : null,
    receivables: finance ? result.receivables : null,
  }
}
function issueArgs(ctx: AdminContext, issue: TrainingIssue) {
  courses(ctx)
  return { p_run_id: issue.run_id, p_issue: issue.code, p_fingerprint: issue.fingerprint }
}
export async function acknowledge(ctx: AdminContext, issue: TrainingIssue) {
  await scopedRpc(ctx, 'acknowledge_training_issue', {
    ...issueArgs(ctx, issue),
    p_acknowledged: !issue.acknowledged,
  })
  await assertCurrent(ctx.client, ctx.session)
}
export async function assignees(ctx: AdminContext) {
  courses(ctx)
  return trainingEscalationAssignees.parse(await scopedRpc(ctx, 'training_escalation_assignees'))
}
export async function escalate(
  ctx: AdminContext,
  issue: TrainingIssue,
  period: Period,
  filters: Filters,
  zone: string,
  staff: Staff,
  input: Escalation,
) {
  const due = zonedInstant(input.deadline, zone)
  if (
    issue.escalation ||
    !staff.some((i) => i.id === input.assignee) ||
    !due ||
    Date.parse(due) <= Date.now() ||
    Date.parse(due) > Date.parse(issue.starts_at)
  )
    throw new Error('deadline')
  const payload = {
    ...issueArgs(ctx, issue),
    ...periodArgs(ctx, period),
    ...filterArgs(filters),
    p_assignee_id: input.assignee,
    p_due_at: due,
    p_reason: z.string().trim().min(3).max(1000).parse(input.reason),
  }
  const result = trainingEscalationSchema.parse(await scopedRpc(ctx, 'escalate_training_issue', payload))
  await assertCurrent(ctx.client, ctx.session)
  return result
}
