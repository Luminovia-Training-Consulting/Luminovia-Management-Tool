import { z } from 'zod'
import {
  courseSeriesResult as resultSchema,
  courseSeriesRequest,
} from '../../shared/courses/course-series-schema'
import { addCalendarDays, parseCivilDate, validZone } from '../../shared/courses/instants'
import { jobEditReceiptSchema, jobEditSnapshotSchema } from '../../shared/jobs/job-edit'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
import type { Selection } from './course-presets'
import { dayKey } from './agenda'
import { instant, localMinute } from './agenda-command'
import { activeCompanyPage } from './company-directory'
import { courseDetail, courseRequest, type CourseDetail, type CourseSession } from './course-library'
import { sessionRequest, sessionRequestRaw } from './order-request'
import { safeRandomUuid } from './random-uuid'
import {
  BUSY_RETRY_DELAYS_MS,
  RPC_TIMEOUT_MS,
  isAuthTokenError,
  resolveCurrentSession,
  shouldRetryBusyRpc,
  sleepAbortable,
  type NativeRpcArgs,
  type NativeRpcName,
} from './scoped-rpc'
import type { CourseTemplate, TemplateContext } from './template-library'

type PlanningRpcName = Extract<
  NativeRpcName,
  'save_course_run' | 'save_course_template' | 'organisation_directory' | 'plan_course_series'
>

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
  args: NativeRpcArgs<K>,
  allowCompany = false,
) {
  if (!(allowCompany ? canManageTemplates(ctx.permissions, ctx.roles) : mayPlan(ctx.permissions)))
    throw new Error('denied')
  const { client, session, signal } = ctx
  if (name !== 'save_course_run' && name !== 'save_course_template') {
    return sessionRequestRaw(client, session, name, args as Record<string, unknown>, signal)
  }
  signal.throwIfAborted()
  let activeSession = (await resolveCurrentSession(client, session)).session
  signal.throwIfAborted()
  let tokenRetried = false
  let busyAttempt = 0
  for (;;) {
    const { data, error, status } = await client
      .rpc(name, args)
      .setHeader('Authorization', 'Bearer ' + activeSession.access_token)
      .setHeader('X-Luminovia-Editor', 'course-v1')
      .abortSignal(abortSignalAny([signal, abortSignalTimeout(RPC_TIMEOUT_MS)]))
    signal.throwIfAborted()
    if (!error) {
      await resolveCurrentSession(client, activeSession)
      signal.throwIfAborted()
      return data
    }
    if (!tokenRetried && isAuthTokenError(error, status)) {
      const resolved = await resolveCurrentSession(client, activeSession)
      signal.throwIfAborted()
      if (resolved.rotated) {
        activeSession = resolved.session
        tokenRetried = true
        continue
      }
    }
    const delay = BUSY_RETRY_DELAYS_MS[busyAttempt++]
    if (delay === undefined || !shouldRetryBusyRpc(error, status, args as Record<string, unknown>)) {
      throw error
    }
    await sleepAbortable(delay, signal)
    activeSession = (await resolveCurrentSession(client, activeSession)).session
    signal.throwIfAborted()
  }
}

export async function templatePlanningBudget(ctx: PlannerContext, templateId: string) {
  if (!canManageTemplates(ctx.permissions, ctx.roles)) throw new Error('denied')
  const data = await sessionRequest(
    ctx.client,
    ctx.session,
    'course_template_planning_budget',
    { p_template_id: uuid.parse(templateId) },
    ctx.signal,
  )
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
      ...(after ? { after: uuid.parse(after) } : {}),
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
function deviceZone(): string {
  const resolved = Intl.DateTimeFormat().resolvedOptions().timeZone
  return validZone(resolved) ? resolved : 'UTC'
}
function resolveDraftZone(run?: Pick<CourseDetail, 'time_zone'>, timeZone?: string): string {
  const candidate = run?.time_zone || timeZone
  if (candidate) return validZone(candidate) ? candidate : 'UTC'
  return deviceZone()
}
function resolveMutationZone(run?: Pick<CourseDetail, 'time_zone'>, timeZone?: string): string {
  const candidate = run?.time_zone || timeZone
  if (candidate) {
    if (!validZone(candidate)) throw new Error('invalid_time')
    return candidate
  }
  return deviceZone()
}
export function localSlot(day: Date, timeZone?: string): SlotDraft {
  const key = timeZone !== undefined ? localMinute(day, timeZone).slice(0, 10) : dayKey(day)
  return { start: key + 'T09:00', end: key + 'T16:00' }
}
export function runDraft(run?: CourseDetail, template?: CourseTemplate, timeZone?: string) {
  const zone = resolveDraftZone(run, timeZone)
  const defaultDay = addCalendarDays(localMinute(new Date(), zone).slice(0, 10), 1)
  return {
    template: run?.template_id ?? template?.id ?? '',
    company: run?.organisation_id ?? template?.owner_organisation_id ?? '',
    delivery: run?.delivery_type ?? 'online',
    venue: run?.venue ?? '',
    language: run?.teaching_language ?? '',
    archived: !!run?.archived_at,
    slots: run?.course_sessions.length
      ? run.course_sessions.map((s): SlotDraft => ({
          start: localMinute(new Date(s.starts_at), zone),
          end: localMinute(new Date(s.ends_at), zone),
          original: s,
        }))
      : [{ start: `${defaultDay}T09:00`, end: `${defaultDay}T16:00` }],
  }
}
export type RunDraft = ReturnType<typeof runDraft>
function stamp(value: string, original?: string, timeZone?: string) {
  return original && localMinute(new Date(original), timeZone) === value ? original : instant(value, timeZone)
}
function sessions(slots: SlotDraft[], timeZone: string) {
  if (!slots.length || slots.length > 60) throw new Error('invalid_time')
  const rows = slots
    .map(({ start, end, original }) => ({
      starts_at: stamp(start, original?.starts_at, timeZone),
      ends_at: stamp(end, original?.ends_at, timeZone),
    }))
    .sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
  let end = -Infinity
  for (const row of rows) {
    const start = Date.parse(row.starts_at)
    const rowEnd = Date.parse(row.ends_at)
    if (!Number.isFinite(start) || !Number.isFinite(rowEnd) || start < end || start >= rowEnd)
      throw new Error('invalid_time')
    end = rowEnd
  }
  return rows
}
function delivery(values: RunDraft) {
  return {
    delivery_type: z.enum(['online', 'onsite']).parse(values.delivery),
    venue: z.string().max(500).parse(values.venue),
  }
}
export function runPayload(values: RunDraft, run?: CourseDetail, timeZone?: string) {
  const organisation_id = values.company ? uuid.parse(values.company) : null
  const template_id = uuid.parse(values.template)
  if (run && (run.jobs.length || organisation_id !== run.organisation_id || template_id !== run.template_id))
    throw new Error('locked')
  const language = z.enum(['de', 'en', '']).parse(values.language)
  const zone = resolveMutationZone(run, timeZone)
  return {
    p_id: run ? uuid.parse(run.id) : null,
    p_payload: {
      template_id,
      organisation_id,
      ...delivery(values),
      time_zone: zone,
      ...((run?.teaching_language ?? '') !== language && { teaching_language: language }),
      published: run?.published ?? false,
      archived: values.archived,
      sessions: sessions(values.slots, zone),
    },
  }
}
export async function saveRun(ctx: PlannerContext, values: RunDraft, run?: CourseDetail, timeZone?: string) {
  const payload = runPayload(values, run, timeZone)
  const id = uuid.safeParse(await rpc(ctx, 'save_course_run', payload)).data
  if (!id || (payload.p_id && payload.p_id !== id)) throw new Error('unconfirmed')
  return id
}
function scheduleBlocked(message: string) {
  return Object.assign(new Error('locked'), { userMessage: message })
}
export function isConflictError(error: unknown) {
  if (!error || typeof error !== 'object') return false
  const code = 'code' in error ? String(error.code) : ''
  const status = 'status' in error ? Number(error.status) : undefined
  const message = error instanceof Error ? error.message : ''
  return code === 'PT409' || code === '40001' || status === 409 || message === 'STALE'
}
function editableOrder(ctx: PlannerContext, run: CourseDetail) {
  if (!mayPlan(ctx.permissions) || !ctx.permissions.includes('jobs.manage')) throw new Error('denied')
  const job = run.jobs[0]
  if (run.archived_at) throw scheduleBlocked('Archivierte Kurse können nicht umterminiert werden.')
  if (run.jobs.length !== 1 || !job) {
    throw scheduleBlocked('Nur Kurse mit genau einem verknüpften Auftrag können hier umterminiert werden.')
  }
  if (job.status === 'archived') {
    throw scheduleBlocked('Archivierte Aufträge können nicht umterminiert werden.')
  }
  return job
}
export type LinkedSchedule = {
  mode: 'offer' | 'direct_edit'
  actor: string
  run: CourseDetail
  job: string
  version: number
  assignmentId?: string | null
  reasonRequired: boolean
}
export async function inspectLinkedSchedule(ctx: PlannerContext, run: CourseDetail): Promise<LinkedSchedule> {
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
  if (!rights.can_manage || rights.organisation_id !== run.organisation_id) {
    throw scheduleBlocked('Keine Berechtigung für die Terminänderung dieses Auftrags.')
  }
  if (rights.can_edit && rights.can_edit_schedule) {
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
      throw scheduleBlocked(
        'Der Kurs oder die Auftragsverknüpfung wurde zwischenzeitlich geändert. Bitte neu laden.',
      )
    return {
      mode: 'offer',
      actor: session.user.id,
      run: fresh,
      job: job.id,
      version: rights.version,
      reasonRequired: false,
    }
  }
  const snapshot = jobEditSnapshotSchema.parse(
    await sessionRequest(client, session, 'job_direct_edit_snapshot', { p_job_id: job.id }, signal),
  )
  if (snapshot.job_id !== job.id) {
    throw scheduleBlocked('Die Auftragsdaten stimmen nicht überein. Bitte neu laden.')
  }
  if (snapshot.fields.status === 'archived') {
    throw scheduleBlocked('Archivierte Aufträge können nicht umterminiert werden.')
  }
  const data = await sessionRequest(
    client,
    session,
    'course_library',
    courseRequest(session.user.id, run.id, true),
    signal,
  )
  const fresh = courseDetail(data, run.id)
  if (!fresh || fresh.organisation_id !== rights.organisation_id || editableOrder(ctx, fresh).id !== job.id) {
    throw scheduleBlocked(
      'Der Kurs oder die Auftragsverknüpfung wurde zwischenzeitlich geändert. Bitte neu laden.',
    )
  }
  if (snapshot.assignment_id) {
    const freshJob = fresh.jobs[0]
    if (freshJob?.capacity && freshJob.capacity > 1) {
      throw scheduleBlocked(
        'Termine eines mehrfach besetzten Auftrags können hier nicht direkt geändert werden.',
      )
    }
    if (fresh.course_sessions.some((slot) => Date.parse(slot.starts_at) <= Date.now())) {
      throw scheduleBlocked(
        'Bereits begonnene Termine eines besetzten Auftrags können nicht mehr direkt verschoben werden.',
      )
    }
  }
  return {
    mode: 'direct_edit',
    actor: session.user.id,
    run: fresh,
    job: job.id,
    version: snapshot.version,
    assignmentId: snapshot.assignment_id,
    reasonRequired: true,
  }
}
export function scheduleChange(scope: LinkedSchedule, slots: SlotDraft[], reason = '') {
  const zone = resolveMutationZone(scope.run)
  const selected = sessions(slots, zone)
  const original = scope.run.course_sessions
  if (
    original.length === selected.length &&
    selected.every((row) =>
      original.some((prev) => prev.starts_at === row.starts_at && prev.ends_at === row.ends_at),
    )
  )
    throw new Error('unchanged')
  if (scope.mode === 'direct_edit' && scope.assignmentId) {
    if (selected.some((row) => Date.parse(row.starts_at) <= Date.now())) {
      throw scheduleBlocked('Neue Termine für einen besetzten Auftrag müssen in der Zukunft liegen.')
    }
  }
  const deadline = scope.run.jobs[0]?.claim_deadline
  if (deadline && selected[0] && Date.parse(selected[0].starts_at) < Date.parse(deadline))
    throw new Error('deadline')
  const trimmedReason = reason.trim()
  if (scope.reasonRequired) {
    if (trimmedReason.includes('\0') || trimmedReason.length < 5 || trimmedReason.length > 2000) {
      throw new Error('reason_required')
    }
  }
  return {
    p_job_id: scope.job,
    p_expected_version: scope.version,
    p_action: 'edit' as const,
    p_request_id: safeRandomUuid(),
    p_payload: { sessions: selected },
    ...(scope.reasonRequired ? { p_reason: trimmedReason } : {}),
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
    throw scheduleBlocked('Die Planungsdaten sind veraltet. Bitte neu laden.')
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
  if (scope.mode === 'direct_edit') {
    const cleanReason = z
      .string()
      .trim()
      .min(5)
      .max(2000)
      .refine((value) => !value.includes('\0'))
      .parse(change.p_reason ?? '')
    const receipt = jobEditReceiptSchema.parse(
      await sessionRequest(
        ctx.client,
        ctx.session,
        'apply_job_direct_edit',
        {
          p_job_id: job.id,
          p_expected_version: scope.version,
          p_request_id: uuid.parse(change.p_request_id),
          p_payload: { sessions: rows },
          p_reason: cleanReason,
        },
        ctx.signal,
      ),
    )
    if (receipt.job_id !== job.id || receipt.version <= scope.version) throw new Error('unconfirmed')
    return
  }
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

function shift(input: string, days: number): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(input)
  if (!match) throw new Error('invalid_time')
  const datePart = `${match[1]}-${match[2]}-${match[3]}`
  const hour = Number(match[4])
  const minute = Number(match[5])
  if (!parseCivilDate(datePart) || hour > 23 || minute > 59) throw new Error('invalid_time')
  return `${addCalendarDays(datePart, days)}T${match[4]}:${match[5]}`
}
export function seriesPayload(
  values: RunDraft,
  count: number,
  weeks: number,
  classes: string[] = [],
  preset?: Selection,
  timeZone?: string,
) {
  if (preset && preset.organisation_id !== values.company) throw new Error('company')
  z.int().min(2).max(12).parse(count)
  z.int().min(1).max(52).parse(weeks)
  const zone = resolveMutationZone(undefined, timeZone)
  const first = sessions(values.slots, zone)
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
              zone,
            ),
    }
  })
  return {
    p_template_id: uuid.parse(values.template),
    p_organisation_id: uuid.parse(values.company),
    p_time_zone: zone,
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
  if (error && typeof error === 'object' && 'userMessage' in error && typeof error.userMessage === 'string') {
    return error.userMessage
  }
  const code = error && typeof error === 'object' && 'code' in error ? error.code : undefined
  if (code === '42501' || code === 'PT403' || (error instanceof Error && error.message === 'denied'))
    return 'Keine Berechtigung für diese Änderung.'
  if (code === 'PT409' || code === '40001' || (error instanceof Error && error.message === 'locked'))
    return 'Die Planung wurde geändert oder ist durch einen Auftrag gesperrt. Bitte neu laden.'
  if (error instanceof Error && error.message === 'reason_required')
    return 'Bitte eine Begründung angeben (mind. 5 Zeichen).'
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
