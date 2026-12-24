import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { zonedInstantForEdit, zonedInstantForScheduleEdit } from '../../shared/courses/dates'
import type { JsonValue } from '../../shared/generated/rust/json-value'
import { jobEditReceiptSchema, jobEditSnapshotSchema } from '../../shared/jobs/job-edit'
import type { SlotDraft } from './course-planning'
import { getDateTimeFormatter } from './format-cache'
import { readJob } from './jobs'
import { readJobLifecycleRaw } from './job-staffing'
import { createScopedSessionRpc } from './order-request'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })
const sessionPair = z.object({ starts_at: instant, ends_at: instant })
const jobCurrencies = ['EUR', 'AUD', 'USD', 'CHF'] as const
const jobRateUnits = ['fixed_total', 'per_day', 'per_hour', 'per_teaching_unit'] as const
const jobStatuses = ['draft', 'published', 'filled', 'archived'] as const
type JobCurrency = (typeof jobCurrencies)[number]
type JobRateUnit = (typeof jobRateUnits)[number]
type JobStatus = (typeof jobStatuses)[number]

const lifecycleEditSchema = z.object({
  version: z.int().positive(),
  capacity: z.int().positive().optional(),
  confirmed_count: z.int().nonnegative().optional(),
  can_edit: z.boolean(),
  can_edit_metadata: z.boolean().optional(),
  can_edit_schedule: z.boolean().optional(),
  can_edit_course_details: z.boolean().optional(),
})

export interface JobDirectEditContext {
  client: SupabaseClient
  session: Session
  signal: AbortSignal
}

export interface JobDirectEditSession extends SlotDraft {
  originalStart?: string
  originalEnd?: string
}

export interface JobDirectEditDraft {
  title: string
  description: string
  deliveryType: 'online' | 'onsite'
  location: string
  claimDeadline: string
  terms: string
  status: JobStatus
  currency: JobCurrency
  rateUnit: JobRateUnit
  requiresContract: boolean
  amount: string
  totalAmount: string
  grossAmount: string
  grossTotalAmount: string
  dailyPlatformShare: string
  sessions: JobDirectEditSession[]
  reason: string
}

export interface JobDirectEditSnapshot {
  jobId: string
  version: number
  timeZone: string
  status: JobStatus
  hasConfirmedClaim: boolean
  isArchived: boolean
  companyInternal: boolean
  canEditMetadata: boolean
  canEditFull: boolean
  canEditSchedule: boolean
  canEditCourseDetails: boolean
  canEditCompensation: boolean
  canEditGross: boolean
  canEditCurrencyAndUnit: boolean
  canEditContract: boolean
  canEditStatus: boolean
  hasDailyPlatformShare: boolean
  compensationCap: { amount: number; total_amount: number; currency: string } | null
  metadataOnly: boolean
  originalDeadline: string | null
  initial: JobDirectEditDraft
}

function moneyToInput(value: unknown): string {
  return typeof value === 'number' && Number.isFinite(value) ? value.toFixed(2) : ''
}

function parseMoneyInput(raw: string, label: string, allowEmpty = false): number | null {
  const trimmed = raw.trim().replace(',', '.')
  if (!trimmed) {
    if (allowEmpty) return null
    throw new Error(`Bitte einen gültigen Betrag für „${label}“ eingeben.`)
  }
  const value = Number(trimmed)
  if (!Number.isFinite(value) || value < 0 || value > 9_999_999_999.99) {
    throw new Error(`Bitte einen gültigen Betrag für „${label}“ eingeben.`)
  }
  return Math.round(value * 100) / 100
}

function toCents(value: number | null): number | null {
  return value === null ? null : Math.round(value * 100)
}

export function formatZonedMinute(iso: string, timeZone: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  try {
    const parts = getDateTimeFormatter('en-CA', {
      timeZone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      hourCycle: 'h23',
    }).formatToParts(date)
    const part = (type: string) => parts.find((item) => item.type === type)?.value ?? ''
    const hour = part('hour') === '24' ? '00' : part('hour')
    return `${part('year')}-${part('month')}-${part('day')}T${hour}:${part('minute')}`
  } catch {
    return ''
  }
}

export async function loadJobDirectEditSnapshot(
  ctx: JobDirectEditContext,
  jobId: string,
  options: { companyInternal?: boolean } = {},
): Promise<JobDirectEditSnapshot> {
  const validId = uuid.parse(jobId)
  const rpc = createScopedSessionRpc(ctx.client, ctx.session, ctx.signal)
  const [snapshotOutcome, rawLifecycle] = await Promise.all([
    rpc('job_direct_edit_snapshot', { p_job_id: validId }).then(
      (value) => ({ ok: true as const, value }),
      (cause: unknown) => ({ ok: false as const, cause }),
    ),
    readJobLifecycleRaw(rpc, validId, ctx.session.user.id, true).catch(() => null),
  ])
  const lc = rawLifecycle ? lifecycleEditSchema.safeParse(rawLifecycle).data : undefined

  if (!snapshotOutcome.ok) {
    if (!lc?.can_edit_metadata) throw snapshotOutcome.cause
    const detail = await readJob(ctx.client, ctx.session, validId, ctx.signal, true)
    if (detail.status === 'archived' || detail.dispatch_only) throw snapshotOutcome.cause
    const timeZone = detail.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone
    const deliveryType = detail.delivery_type === 'onsite' ? 'onsite' : 'online'
    const rawDeadline = detail.claim_deadline
    return {
      jobId: validId,
      version: lc.version,
      timeZone,
      status: detail.status,
      hasConfirmedClaim: detail.confirmed_count > 0 || (lc.confirmed_count ?? 0) > 0,
      isArchived: false,
      companyInternal: Boolean(options.companyInternal || detail.company_internal),
      canEditMetadata: true,
      canEditFull: false,
      canEditSchedule: false,
      canEditCourseDetails: false,
      canEditCompensation: false,
      canEditGross: false,
      canEditCurrencyAndUnit: false,
      canEditContract: false,
      canEditStatus: false,
      hasDailyPlatformShare: false,
      compensationCap: null,
      metadataOnly: true,
      originalDeadline: rawDeadline,
      initial: {
        title: detail.title,
        description: detail.description,
        deliveryType,
        location: detail.location,
        claimDeadline: rawDeadline ? formatZonedMinute(rawDeadline, timeZone) : '',
        terms: detail.terms,
        status: detail.status,
        currency: detail.currency,
        rateUnit: jobRateUnits.includes(detail.rate_unit as JobRateUnit)
          ? (detail.rate_unit as JobRateUnit)
          : 'fixed_total',
        requiresContract: detail.requires_contract,
        amount: '',
        totalAmount: '',
        grossAmount: '',
        grossTotalAmount: '',
        dailyPlatformShare: '',
        sessions: detail.job_sessions.map((item) => ({
          start: formatZonedMinute(item.starts_at, timeZone),
          end: formatZonedMinute(item.ends_at, timeZone),
          originalStart: item.starts_at,
          originalEnd: item.ends_at,
        })),
        reason: '',
      },
    }
  }

  const snap = jobEditSnapshotSchema.parse(snapshotOutcome.value)
  if (snap.job_id !== validId) throw new Error('target_mismatch')
  const f = snap.fields
  const str = (key: string) => (typeof f[key] === 'string' ? f[key] : '')
  const timeZone = str('time_zone') || Intl.DateTimeFormat().resolvedOptions().timeZone
  const rawStatus = str('status')
  const status: JobStatus = jobStatuses.includes(rawStatus as JobStatus) ? (rawStatus as JobStatus) : 'draft'
  const rawCurrency = str('currency')
  const currency: JobCurrency = jobCurrencies.includes(rawCurrency as JobCurrency)
    ? (rawCurrency as JobCurrency)
    : 'EUR'
  const rawRateUnit = str('rate_unit')
  const rateUnit: JobRateUnit = jobRateUnits.includes(rawRateUnit as JobRateUnit)
    ? (rawRateUnit as JobRateUnit)
    : 'fixed_total'
  const deliveryType = str('delivery_type') === 'onsite' ? 'onsite' : 'online'
  const rawDeadline = typeof f.claim_deadline === 'string' ? f.claim_deadline : null
  const parsedSessions = z.array(sessionPair).safeParse(f.sessions).data ?? []
  const hasConfirmedClaim = snap.assignment_id !== null || (lc?.confirmed_count ?? 0) > 0
  const isArchived = status === 'archived'
  const companyInternal = Boolean(options.companyInternal || f.company_internal === true)
  const canEditMetadata = !isArchived && (lc?.can_edit_metadata ?? true)
  const canEditFull =
    !isArchived &&
    (hasConfirmedClaim
      ? snap.assignment_id !== null && (lc?.capacity ?? 1) === 1
      : Boolean(lc?.can_edit ?? true))
  const canEditSchedule = !isArchived && canEditFull && (hasConfirmedClaim || lc?.can_edit_schedule !== false)
  const canEditCourseDetails =
    !isArchived && !hasConfirmedClaim && canEditFull && lc?.can_edit_course_details !== false
  const canEditCompensation = !isArchived && canEditFull && !companyInternal && snap.can_edit_compensation
  const canEditGross =
    !isArchived && canEditFull && !hasConfirmedClaim && !companyInternal && snap.can_edit_gross
  const hasDailyPlatformShare =
    !isArchived &&
    canEditFull &&
    !hasConfirmedClaim &&
    !companyInternal &&
    Object.hasOwn(f, 'platform_share_per_teaching_day') &&
    f.platform_share_per_teaching_day !== undefined
  const canEditCurrencyAndUnit =
    !isArchived &&
    canEditFull &&
    !hasConfirmedClaim &&
    !companyInternal &&
    (status === 'draft' || status === 'published') &&
    (canEditCompensation || canEditGross)
  const canEditContract =
    !isArchived &&
    canEditFull &&
    !hasConfirmedClaim &&
    !companyInternal &&
    (status === 'draft' || status === 'published')
  const canEditStatus = !isArchived && canEditFull && (!hasConfirmedClaim || status === 'draft')
  const initial: JobDirectEditDraft = {
    title: str('title'),
    description: str('description'),
    deliveryType,
    location: str('location'),
    claimDeadline: rawDeadline ? formatZonedMinute(rawDeadline, timeZone) : '',
    terms: str('terms'),
    status,
    currency,
    rateUnit,
    requiresContract: f.requires_contract === true,
    amount: moneyToInput(f.amount),
    totalAmount: moneyToInput(f.total_amount),
    grossAmount: moneyToInput(f.gross_amount),
    grossTotalAmount: moneyToInput(f.gross_total_amount),
    dailyPlatformShare: moneyToInput(f.platform_share_per_teaching_day),
    sessions: parsedSessions.map((item) => ({
      start: formatZonedMinute(item.starts_at, timeZone),
      end: formatZonedMinute(item.ends_at, timeZone),
      originalStart: item.starts_at,
      originalEnd: item.ends_at,
    })),
    reason: '',
  }
  return {
    jobId: validId,
    version: lc?.version ?? snap.version,
    timeZone,
    status,
    hasConfirmedClaim,
    isArchived,
    companyInternal,
    canEditMetadata,
    canEditFull,
    canEditSchedule,
    canEditCourseDetails,
    canEditCompensation,
    canEditGross,
    canEditCurrencyAndUnit,
    canEditContract,
    canEditStatus,
    hasDailyPlatformShare,
    compensationCap: snap.compensation_cap ?? null,
    metadataOnly: !canEditFull && canEditMetadata,
    originalDeadline: rawDeadline,
    initial,
  }
}

function resolveSessions(draft: JobDirectEditDraft, zone: string) {
  if (!draft.sessions.length || draft.sessions.length > 60) {
    throw new Error('Bitte mindestens einen und höchstens 60 Termine angeben.')
  }
  const rows = draft.sessions
    .map((slot) => {
      const starts_at = zonedInstantForScheduleEdit(slot.start, zone, slot.originalStart, zone)
      const ends_at = zonedInstantForScheduleEdit(slot.end, zone, slot.originalEnd, zone)
      if (!starts_at || !ends_at) {
        throw new Error('Bitte gültige, eindeutige Zeiten in der Auftragszeitzone eingeben.')
      }
      if (Date.parse(ends_at) <= Date.parse(starts_at)) {
        throw new Error('Das Ende jedes Termins muss nach dem Beginn liegen.')
      }
      return { starts_at, ends_at }
    })
    .sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
  for (let i = 1; i < rows.length; i++) {
    if (Date.parse(rows[i]!.starts_at) < Date.parse(rows[i - 1]!.ends_at)) {
      throw new Error('Termine dürfen sich nicht überschneiden.')
    }
  }
  return rows
}

export async function saveJobDirectEdit(
  ctx: JobDirectEditContext,
  snapshot: JobDirectEditSnapshot,
  draft: JobDirectEditDraft,
  requestId: string,
): Promise<{ changed: boolean }> {
  if (snapshot.isArchived || (!snapshot.canEditFull && !snapshot.canEditMetadata)) {
    throw new Error('Dieser Auftrag kann derzeit nicht bearbeitet werden.')
  }
  const title = draft.title.trim()
  if (!title || title.length > 200) throw new Error('Bitte einen gültigen Titel (1–200 Zeichen) eingeben.')
  if (draft.description.length > 12000) throw new Error('Die Beschreibung darf maximal 12.000 Zeichen haben.')
  const rpc = createScopedSessionRpc(ctx.client, ctx.session, ctx.signal)
  const payload: Record<string, JsonValue> = {}
  if (title !== snapshot.initial.title.trim()) payload.title = title
  if (draft.description !== snapshot.initial.description) payload.description = draft.description

  if (!snapshot.metadataOnly) {
    if (
      snapshot.canEditCourseDetails &&
      !snapshot.hasConfirmedClaim &&
      draft.deliveryType !== snapshot.initial.deliveryType
    ) {
      payload.delivery_type = draft.deliveryType
    }
    if (draft.location.length > 500) throw new Error('Der Ort darf maximal 500 Zeichen haben.')
    if (draft.location !== snapshot.initial.location) {
      if (
        snapshot.hasConfirmedClaim &&
        draft.deliveryType === 'online' &&
        !/^https:\/\/\S+/i.test(draft.location.trim())
      ) {
        throw new Error('Bei Online-Aufträgen mit Zuweisung muss der Ort eine gültige https-URL sein.')
      }
      payload.location = draft.location
    }
    if (draft.terms.length > 12000) throw new Error('Die Bedingungen dürfen maximal 12.000 Zeichen haben.')
    if (draft.terms !== snapshot.initial.terms) payload.terms = draft.terms

    const prevSessions = snapshot.initial.sessions.length
      ? resolveSessions(snapshot.initial, snapshot.timeZone)
      : []
    let effectiveSessions = prevSessions
    if (snapshot.canEditSchedule) {
      if (snapshot.initial.sessions.length > 0 && !draft.sessions.length) {
        throw new Error('Bitte mindestens einen Termin angeben.')
      }
      if (draft.sessions.length) {
        const nextSessions = resolveSessions(draft, snapshot.timeZone)
        effectiveSessions = nextSessions
        const sameSessions =
          nextSessions.length === prevSessions.length &&
          nextSessions.every(
            (item, index) =>
              item.starts_at === prevSessions[index]!.starts_at &&
              item.ends_at === prevSessions[index]!.ends_at,
          )
        if (!sameSessions) {
          if (snapshot.hasConfirmedClaim && Date.parse(nextSessions[0]!.starts_at) <= Date.now()) {
            throw new Error('Bei bestätigter Zuweisung muss der erste Termin in der Zukunft liegen.')
          }
          payload.sessions = nextSessions
        }
      }
    }

    let effectiveDeadline = snapshot.originalDeadline
    if (draft.claimDeadline !== snapshot.initial.claimDeadline) {
      const resolved = draft.claimDeadline
        ? zonedInstantForEdit(
            draft.claimDeadline,
            snapshot.timeZone,
            snapshot.initial.claimDeadline,
            snapshot.originalDeadline,
          )
        : null
      if (draft.claimDeadline && !resolved) {
        throw new Error('Bitte eine gültige, eindeutige Annahmefrist eingeben.')
      }
      if (resolved && Date.parse(resolved) <= Date.now()) {
        throw new Error('Die Annahmefrist muss in der Zukunft liegen.')
      }
      effectiveDeadline = resolved
      payload.claim_deadline = resolved
    }

    const firstStartMs = effectiveSessions[0] ? Date.parse(effectiveSessions[0].starts_at) : undefined
    if (
      effectiveDeadline &&
      firstStartMs !== undefined &&
      (payload.claim_deadline !== undefined || payload.sessions !== undefined) &&
      Date.parse(effectiveDeadline) > firstStartMs
    ) {
      throw new Error('Die Annahmefrist darf nicht nach dem ersten Termin liegen.')
    }

    if (snapshot.canEditStatus && draft.status !== snapshot.initial.status) {
      if (snapshot.hasConfirmedClaim && draft.status !== 'published') {
        throw new Error('Bei bestätigter Zuweisung kann der Status nur auf „Veröffentlicht“ gesetzt werden.')
      }
      if (draft.status === 'published') {
        if (firstStartMs === undefined || firstStartMs <= Date.now()) {
          throw new Error('Vor der Veröffentlichung muss der erste Termin in der Zukunft liegen.')
        }
        if (effectiveDeadline && Date.parse(effectiveDeadline) <= Date.now()) {
          throw new Error('Vor der Veröffentlichung muss die Annahmefrist in der Zukunft liegen.')
        }
      }
      if (draft.status === 'draft' || draft.status === 'published' || draft.status === 'archived') {
        payload.status = draft.status
      }
    }

    if (snapshot.canEditContract && draft.requiresContract !== snapshot.initial.requiresContract) {
      payload.requires_contract = draft.requiresContract
    }
    if (snapshot.canEditCurrencyAndUnit) {
      if (draft.currency !== snapshot.initial.currency) payload.currency = draft.currency
      if (draft.rateUnit !== snapshot.initial.rateUnit) payload.rate_unit = draft.rateUnit
    }
    if (snapshot.canEditCompensation) {
      const nextRate = parseMoneyInput(draft.amount, 'Honorarsatz', true)
      const nextTotal =
        draft.rateUnit === 'fixed_total'
          ? nextRate
          : parseMoneyInput(draft.totalAmount, 'Gesamthonorar', true)
      const prevRate = parseMoneyInput(snapshot.initial.amount, 'Honorarsatz', true)
      const prevTotal = parseMoneyInput(snapshot.initial.totalAmount, 'Gesamthonorar', true)
      const rateChanged = toCents(nextRate) !== toCents(prevRate)
      const totalChanged = toCents(nextTotal) !== toCents(prevTotal)
      if (rateChanged || totalChanged) {
        if (nextRate === null || nextTotal === null || nextRate <= 0 || nextTotal <= 0) {
          throw new Error('Honorarsatz und Gesamthonorar müssen größer als 0 sein.')
        }
        if (draft.rateUnit === 'fixed_total' && toCents(nextRate) !== toCents(nextTotal)) {
          throw new Error('Bei Pauschalvergütung müssen Satz und Gesamtbetrag übereinstimmen.')
        }
        if (snapshot.compensationCap) {
          if (
            toCents(nextRate)! > toCents(snapshot.compensationCap.amount)! ||
            toCents(nextTotal)! > toCents(snapshot.compensationCap.total_amount)!
          ) {
            throw new Error(
              `Das Honorar darf die Obergrenze (${snapshot.compensationCap.amount.toFixed(2)} / ${snapshot.compensationCap.total_amount.toFixed(2)} ${snapshot.compensationCap.currency}) nicht überschreiten.`,
            )
          }
        }
        if (rateChanged) payload.amount = nextRate
        if (totalChanged) payload.total_amount = nextTotal
      }
    }
    if (snapshot.canEditGross) {
      const nextGross = parseMoneyInput(draft.grossAmount, 'Bruttosatz', true)
      const nextGrossTotal =
        draft.rateUnit === 'fixed_total'
          ? nextGross
          : parseMoneyInput(draft.grossTotalAmount, 'Brutto-Gesamtbetrag', true)
      const prevGross = parseMoneyInput(snapshot.initial.grossAmount, 'Bruttosatz', true)
      const prevGrossTotal = parseMoneyInput(snapshot.initial.grossTotalAmount, 'Brutto-Gesamtbetrag', true)
      const grossChanged = toCents(nextGross) !== toCents(prevGross)
      const grossTotalChanged = toCents(nextGrossTotal) !== toCents(prevGrossTotal)
      if (grossChanged || grossTotalChanged) {
        if (nextGross === null || nextGrossTotal === null || nextGross <= 0 || nextGrossTotal <= 0) {
          throw new Error('Bruttosatz und Brutto-Gesamtbetrag müssen größer als 0 sein.')
        }
        if (grossChanged) payload.gross_amount = nextGross
        if (grossTotalChanged) payload.gross_total_amount = nextGrossTotal
      }
    }
    if (snapshot.hasDailyPlatformShare) {
      const nextDaily = parseMoneyInput(draft.dailyPlatformShare, 'Plattformanteil pro Tag', true)
      const prevDaily = parseMoneyInput(snapshot.initial.dailyPlatformShare, 'Plattformanteil pro Tag', true)
      if (toCents(nextDaily) !== toCents(prevDaily)) {
        payload.platform_share_per_teaching_day = nextDaily
      }
    }
  }

  const changedKeys = Object.keys(payload)
  if (!changedKeys.length) return { changed: false }

  const onlyMetadata = changedKeys.every((key) => key === 'title' || key === 'description')
  if (snapshot.metadataOnly || (!snapshot.hasConfirmedClaim && onlyMetadata)) {
    const result = await rpc('manage_job_offer', {
      p_job_id: snapshot.jobId,
      p_expected_version: snapshot.version,
      p_action: 'edit_metadata',
      p_request_id: uuid.parse(requestId),
      p_payload: payload,
    })
    if (result !== snapshot.jobId) throw new Error('conflict')
    return { changed: true }
  }

  const reason = draft.reason.trim()
  if (snapshot.hasConfirmedClaim && reason.length < 5) {
    throw new Error('Bitte eine Begründung mit mindestens 5 Zeichen eingeben.')
  }
  if (reason.length > 2000) throw new Error('Die Begründung darf maximal 2.000 Zeichen haben.')
  const receipt = jobEditReceiptSchema.parse(
    await rpc('apply_job_direct_edit', {
      p_job_id: snapshot.jobId,
      p_expected_version: snapshot.version,
      p_request_id: uuid.parse(requestId),
      p_payload: payload,
      p_reason: reason.length >= 5 ? reason : null,
    }),
  )
  if (receipt.job_id !== snapshot.jobId || receipt.version < snapshot.version) throw new Error('conflict')
  return { changed: true }
}

export function jobDirectEditErrorMessage(error: unknown): string {
  const code = typeof error === 'object' && error !== null && 'code' in error ? String(error.code) : ''
  if (code === '42501' || code === 'PT403') return 'Keine Berechtigung zum Bearbeiten dieses Auftrags.'
  if (code === '409' || code === '40001' || code === 'PT409') {
    return 'Der Auftrag wurde inzwischen geändert. Bitte neu laden und erneut versuchen.'
  }
  if (code === '22023') return 'Die Eingaben sind für den aktuellen Auftragsstatus nicht zulässig.'
  if (error instanceof Error && /[äöüÄÖÜß\s]/.test(error.message)) return error.message
  return 'Änderungen konnten nicht gespeichert werden. Bitte Eingaben prüfen und erneut versuchen.'
}
