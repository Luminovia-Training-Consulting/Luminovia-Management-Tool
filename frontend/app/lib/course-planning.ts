import { z } from 'zod'
import {
  courseSeriesResult as resultSchema,
  courseSeriesRequest,
} from '../../shared/courses/course-series-schema'
import type { Selection } from './course-presets'
import { assertCurrent } from './portal-setup'
import { dayKey, localDay } from './agenda'
import { instant, localMinute } from './agenda-command'
import { activeCompanyPage } from './company-directory'
import { courseDetail, courseRequest, type CourseDetail, type CourseSession } from './course-library'
import { sessionRequest } from './order-request'
import type { NativeRpcArgs, NativeRpcName } from './scoped-rpc'
import type { CourseTemplate, TemplateContext } from './template-library'

type PlanningRpcName = Extract<
  NativeRpcName,
  'save_course_run' | 'save_course_template' | 'organisation_directory' | 'plan_course_series'
>
type PlanningRpcArgs<K extends PlanningRpcName> = K extends 'organisation_directory'
  ? | (Omit<Extract<NativeRpcArgs<K>, { p_lookup: 'companies' }>, 'after'> & { after?: string | null })
    | Exclude<NativeRpcArgs<K>, { p_lookup: 'companies' }>
  : NativeRpcArgs<K>

export type PlannerContext = TemplateContext & {
  permissions: readonly string[]
  roles?: readonly string[]
}
const uuid = z.uuid()
export function mayPlan(permissions: readonly string[]) {
  return permissions.includes('courses.manage')
}
export function canManageTemplates(permissions: readonly string[], roles: readonly string[] = []) {
  return mayPlan(permissions) || roles.includes('client')
}
async function rpc<K extends PlanningRpcName>(
  ctx: PlannerContext,
  name: K,
  args: PlanningRpcArgs<K>,
  allowCompany = false,
) {
  if (!(allowCompany ? canManageTemplates(ctx.permissions, ctx.roles) : mayPlan(ctx.permissions)))
    throw new Error('denied')
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const request = client.rpc(name, args).setHeader('Authorization', 'Bearer ' + session.access_token)
  if (name === 'save_course_run' || name === 'save_course_template')
    request.setHeader('X-Luminovia-Editor', 'course-v1')
  const { data, error } = await request.abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}

export async function templatePlanningBudget(ctx: PlannerContext, templateId: string) {
  if (!canManageTemplates(ctx.permissions, ctx.roles)) throw new Error('denied')
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('course_template_planning_budget', { p_template_id: uuid.parse(templateId) })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
  if (data == null) return null
  return (
    z
      .object({
        amount: z.number().positive().max(9999999999),
        currency: z.enum(budgetCurrencies),
        rate_unit: z.enum(budgetUnits.map((unit) => unit.value) as [string, ...string[]]).optional(),
      })
      .safeParse(data).data ?? null
  )
}

export async function planCompanies(ctx: PlannerContext, after?: string) {
  return activeCompanyPage(
    await rpc(ctx, 'organisation_directory', {
      p_lookup: 'companies',
      active: true,
      after: after && uuid.parse(after),
    }),
    after,
  )
}

export function templateDraft(item?: CourseTemplate) {
  return {
    title: item?.title ?? '',
    description: item?.description ?? '',
    syllabus: item?.syllabus ?? '',
    prerequisites: item?.prerequisites ?? '',
    exam_required: item?.exam_required ?? false,
    topic_ids: item?.course_template_topics.map((t) => t.topic_id) ?? [],
    archived: !!item?.archived_at,
    // Owner and fees are only sent when filled in; omission retains the stored values.
    owner: '',
    budget_amount: '',
    budget_currency: 'EUR',
    budget_unit: 'fixed_total',
  }
}
type FullTemplateDraft = ReturnType<typeof templateDraft>
export type TemplateDraft = Omit<
  FullTemplateDraft,
  'owner' | 'budget_amount' | 'budget_currency' | 'budget_unit'
> &
  Partial<Pick<FullTemplateDraft, 'owner' | 'budget_amount' | 'budget_currency' | 'budget_unit'>> & {
    clear_budget?: boolean
  }
export const budgetCurrencies = ['EUR', 'USD', 'CHF', 'AUD'] as const
export const budgetUnits = [
  { value: 'fixed_total', label: 'Pauschal' },
  { value: 'per_day', label: 'Pro Tag' },
  { value: 'per_hour', label: 'Pro Stunde' },
  { value: 'per_teaching_unit', label: 'Pro Unterrichtseinheit' },
] as const

export function templatePayload(draft: TemplateDraft, item?: CourseTemplate) {
  const { owner, budget_amount, budget_currency, budget_unit, clear_budget, ...content } = draft
  const values = z
    .strictObject({
      title: z.string().trim().min(1).max(200),
      description: z.string().max(12000),
      syllabus: z.string().max(30000),
      prerequisites: z.string().max(8000),
      exam_required: z.boolean(),
      topic_ids: z
        .array(uuid)
        .max(50)
        .refine((ids) => new Set(ids).size === ids.length),
      archived: z.boolean(),
    })
    .parse(content)
  const extras: {
    owner_organisation_id?: string
    planning_budget?: { amount: number; currency: string; rate_unit: string } | null
  } = {}
  // Owner and budget are independently protected. Omission retains both unless clear_budget is requested.
  if (owner && !item?.owner_organisation_id) extras.owner_organisation_id = uuid.parse(owner)
  const trimmedBudget = (budget_amount ?? '').trim()
  if (trimmedBudget) {
    const amount = Number(trimmedBudget.replace(',', '.'))
    extras.planning_budget = z
      .strictObject({
        amount: z.number().positive().max(9999999999),
        currency: z.enum(budgetCurrencies),
        rate_unit: z.enum(budgetUnits.map((unit) => unit.value) as [string, ...string[]]),
      })
      .parse({ amount, currency: budget_currency ?? 'EUR', rate_unit: budget_unit ?? 'fixed_total' })
  } else if (clear_budget) {
    extras.planning_budget = null
  }
  return { p_id: item ? uuid.parse(item.id) : null, p_payload: { ...values, ...extras } }
}
export async function saveTemplate(ctx: PlannerContext, draft: TemplateDraft, item?: CourseTemplate) {
  const payload = templatePayload(draft, item)
  if (
    item?.owner_organisation_id &&
    !payload.p_payload.owner_organisation_id &&
    !mayPlan(ctx.permissions) &&
    canManageTemplates(ctx.permissions, ctx.roles)
  ) {
    payload.p_payload.owner_organisation_id = uuid.parse(item.owner_organisation_id)
  }
  const id = uuid.safeParse(await rpc(ctx, 'save_course_template', payload, true)).data
  if (!id || (payload.p_id && payload.p_id !== id)) throw new Error('unconfirmed')
  return id
}

export interface SlotDraft {
  start: string
  end: string
  original?: CourseSession
}
export function localSlot(day: Date): SlotDraft {
  return { start: dayKey(day) + 'T09:00', end: dayKey(day) + 'T16:00' }
}
export function runDraft(run?: CourseDetail, template?: CourseTemplate) {
  return {
    template: run?.template_id ?? template?.id ?? '',
    company: run?.organisation_id ?? template?.owner_organisation_id ?? '',
    delivery: run?.delivery_type ?? 'online',
    venue: run?.venue ?? '',
    language: run?.teaching_language ?? '',
    archived: !!run?.archived_at,
    slots: run?.course_sessions.length
      ? run.course_sessions.map((s): SlotDraft => ({
          start: localMinute(new Date(s.starts_at)),
          end: localMinute(new Date(s.ends_at)),
          original: s,
        }))
      : [localSlot(localDay(new Date(), 1))],
  }
}
export type RunDraft = ReturnType<typeof runDraft>
function stamp(value: string, original?: string) {
  return original && localMinute(new Date(original)) === value ? original : instant(value)
}
function sessions(slots: SlotDraft[]) {
  if (!slots.length || slots.length > 60) throw new Error('invalid_time')
  const rows = slots
    .map(({ start, end, original }) => ({
      starts_at: stamp(start, original?.starts_at),
      ends_at: stamp(end, original?.ends_at),
    }))
    .sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
  let end = -Infinity
  for (const row of rows) {
    const start = Date.parse(row.starts_at)
    if (start < end || start >= Date.parse(row.ends_at)) throw new Error('invalid_time')
    end = Date.parse(row.ends_at)
  }
  return rows
}
function delivery(values: RunDraft) {
  return {
    delivery_type: z.enum(['online', 'onsite']).parse(values.delivery),
    venue: z.string().max(500).parse(values.venue),
  }
}
export function runPayload(values: RunDraft, run?: CourseDetail) {
  const organisation_id = values.company ? uuid.parse(values.company) : null
  const template_id = uuid.parse(values.template)
  if (run && (run.jobs.length || organisation_id !== run.organisation_id || template_id !== run.template_id))
    throw new Error('locked')
  const language = z.enum(['de', 'en', '']).parse(values.language)
  return {
    p_id: run ? uuid.parse(run.id) : null,
    p_payload: {
      template_id,
      organisation_id,
      ...delivery(values),
      time_zone: run?.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone,
      ...((run?.teaching_language ?? '') !== language && { teaching_language: language }),
      published: run?.published ?? false,
      archived: values.archived,
      sessions: sessions(values.slots),
    },
  }
}
export async function saveRun(ctx: PlannerContext, values: RunDraft, run?: CourseDetail) {
  const payload = runPayload(values, run)
  const id = uuid.safeParse(await rpc(ctx, 'save_course_run', payload)).data
  if (!id || (payload.p_id && payload.p_id !== id)) throw new Error('unconfirmed')
  return id
}
function editableOrder(ctx: PlannerContext, run: CourseDetail) {
  if (!mayPlan(ctx.permissions) || !ctx.permissions.includes('jobs.manage')) throw new Error('denied')
  const job = run.jobs[0]
  if (run.archived_at || run.jobs.length !== 1 || !job || job.status === 'archived') throw new Error('locked')
  return job
}
export async function inspectLinkedSchedule(ctx: PlannerContext, run: CourseDetail) {
  const job = editableOrder(ctx, run)
  const { client, session, signal } = ctx
  const rights = z
    .object({
      version: z.int().nonnegative(),
      can_manage: z.boolean(),
      can_edit: z.boolean(),
      can_edit_schedule: z.boolean(),
      organisation_id: uuid.nullable(),
    })
    .parse(await sessionRequest(client, session, 'job_lifecycle', { p_job_id: job.id }, signal))
  if (
    !rights.can_manage ||
    !rights.can_edit ||
    !rights.can_edit_schedule ||
    rights.organisation_id !== run.organisation_id
  )
    throw new Error('locked')
  // Read the linked slots after pinning the offer revision. A stale overview
  // must never become the input for a newer offer.
  const data = await sessionRequest(
    client,
    session,
    'course_library',
    courseRequest(session.user.id, run.id, true),
    signal,
  )
  const fresh = courseDetail(data, run.id)
  if (!fresh || fresh.organisation_id !== rights.organisation_id || editableOrder(ctx, fresh).id !== job.id)
    throw new Error('locked')
  return { actor: session.user.id, run: fresh, job: job.id, version: rights.version }
}
export type LinkedSchedule = Awaited<ReturnType<typeof inspectLinkedSchedule>>
export function scheduleChange(scope: LinkedSchedule, slots: SlotDraft[]) {
  const selected = sessions(slots)
  const original = scope.run.course_sessions
  if (
    original.length === selected.length &&
    selected.every((row) =>
      original.some((prev) => prev.starts_at === row.starts_at && prev.ends_at === row.ends_at),
    )
  )
    throw new Error('unchanged')
  const deadline = scope.run.jobs[0]?.claim_deadline
  if (deadline && selected[0] && Date.parse(selected[0].starts_at) < Date.parse(deadline))
    throw new Error('deadline')
  return {
    p_job_id: scope.job,
    p_expected_version: scope.version,
    p_action: 'edit' as const,
    p_request_id: crypto.randomUUID(),
    p_payload: { sessions: selected },
  }
}
export type ScheduleChange = ReturnType<typeof scheduleChange>
export async function saveLinkedSchedule(ctx: PlannerContext, scope: LinkedSchedule, change: ScheduleChange) {
  const job = editableOrder(ctx, scope.run)
  if (
    scope.actor !== ctx.session.user.id ||
    scope.job !== job.id ||
    change.p_job_id !== job.id ||
    change.p_expected_version !== scope.version
  )
    throw new Error('locked')
  const rows = z
    .array(
      z.strictObject({
        starts_at: z.iso.datetime({ offset: true }),
        ends_at: z.iso.datetime({ offset: true }),
      }),
    )
    .min(1)
    .max(60)
    .parse(change.p_payload.sessions)
  // Restrict writes to the reviewed order and dates. The lifecycle command
  // rechecks the booking state and updates the linked course atomically.
  const result = await sessionRequest(
    ctx.client,
    ctx.session,
    'manage_job_offer',
    {
      p_job_id: job.id,
      p_expected_version: scope.version,
      p_action: 'edit',
      p_request_id: uuid.parse(change.p_request_id),
      p_payload: { sessions: rows },
    },
    ctx.signal,
  )
  if (result !== job.id) throw new Error('unconfirmed')
}

function shift(input: string, days: number) {
  const date = new Date(input)
  if (!Number.isFinite(date.getTime()) || localMinute(date) !== input) throw new Error('invalid_time')
  return dayKey(localDay(date, days)) + input.slice(10)
}
export function seriesPayload(
  values: RunDraft,
  count: number,
  weeks: number,
  classes: string[] = [],
  preset?: Selection,
) {
  if (preset && preset.organisation_id !== values.company) throw new Error('company')
  z.int().min(2).max(12).parse(count)
  z.int().min(1).max(52).parse(weeks)
  const first = sessions(values.slots)
  if (first.some((row) => Date.parse(row.starts_at) <= Date.now())) throw new Error('past_series')
  const p_runs = Array.from({ length: count }, (_, index) => {
    const offset = index * weeks * 7
    return {
      ...delivery(values),
      ...(classes[index] && { class_id: uuid.parse(classes[index]) }),
      ...(preset && {
        operational_preset: {
          id: preset.id,
          revision: preset.revision,
          apply_delivery: preset.apply_delivery,
        },
      }),
      sessions:
        index === 0
          ? first
          : sessions(
              values.slots.map(({ start, end }) => ({
                start: shift(start, offset),
                end: shift(end, offset),
              })),
            ),
    }
  })
  return {
    p_template_id: uuid.parse(values.template),
    p_organisation_id: uuid.parse(values.company),
    p_time_zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    p_runs,
  }
}
export type SeriesDraft = ReturnType<typeof seriesPayload>
export type SeriesResult = z.infer<typeof resultSchema>
export function seriesReceipt(data: unknown, draft: SeriesDraft, save: boolean) {
  const result = resultSchema.safeParse(data).data
  if (!result) throw new Error('unconfirmed')
  if (
    new Set(result.run_ids).size !== result.run_ids.length ||
    result.run_ids.length !== (save && !result.conflicts.length ? draft.p_runs.length : 0) ||
    result.conflicts.some((c) => c.session_no > (draft.p_runs[c.run_no - 1]?.sessions.length ?? 0))
  )
    throw new Error('unconfirmed')
  return result
}
export async function planSeries(ctx: PlannerContext, draft: SeriesDraft, request: string | null) {
  const data = await rpc(
    ctx,
    'plan_course_series',
    courseSeriesRequest.parse({
      ...draft,
      p_request_id: uuid.nullable().parse(request),
    }),
  )
  return seriesReceipt(data, draft, !!request)
}
export const unconfirmed = 'Keine Bestätigung erhalten. Prüfe den aktuellen Stand vor einem weiteren Versuch.'
export function planningFailure(error: unknown) {
  const code = error && typeof error === 'object' && 'code' in error ? error.code : undefined
  if (code === '42501' || code === 'PT403' || (error instanceof Error && error.message === 'denied'))
    return 'Keine Berechtigung für diese Änderung.'
  if (code === 'PT409' || code === '40001' || (error instanceof Error && error.message === 'locked'))
    return 'Die Planung wurde geändert oder ist durch einen Auftrag gesperrt. Bitte neu laden.'
  if (error instanceof Error && error.message === 'invalid_time')
    return 'Bitte eindeutige Zeiten ohne Überschneidungen eingeben. Das Ende muss nach dem Beginn liegen.'
  if (error instanceof Error && error.message === 'past_series')
    return 'Alle Termine einer neuen Serie müssen in der Zukunft liegen.'
  if (error instanceof Error && error.message === 'unchanged') return 'Die Termine sind unverändert.'
  if (error instanceof Error && error.message === 'deadline')
    return 'Der erste Termin darf nicht vor der Bewerbungsfrist beginnen.'
  if (code === '22023' || error instanceof z.ZodError)
    return 'Bitte die Auswahl und alle Pflichtfelder prüfen.'
  if (error instanceof Error && error.message === 'session_changed')
    return 'Die Sitzung hat sich geändert. Bitte neu anmelden.'
  return unconfirmed
}
