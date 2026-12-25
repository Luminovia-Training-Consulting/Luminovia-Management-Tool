import { z } from 'zod'
import { zonedInstant } from '../../shared/courses/dates'
import { currencyCodes } from '../../shared/courses/currencies'
import { scheduledRateQuote } from '../../shared/courses/scheduled-rate'
import { templateTeachingUnitMinutes } from '../../shared/courses/course-building-block-schema'
import { localDay } from './agenda'
import { localSlot, type SlotDraft } from './course-planning'
import type { Retry } from './request-key'
import { accessDenied, type ScopedRpc } from './scoped-rpc'
import { basisNames, kindNames, treatmentNames, type CommercialPreset } from './training-price'
import type { JsonValue } from '../../shared/generated/rust/json-value'

export type JobCreateMode = 'capacity' | 'standard' | 'commission'

export type JobCreateCurrency = (typeof currencyCodes)[number]
export type JobCreateRateUnit = 'fixed_total' | 'per_day' | 'per_hour' | 'per_teaching_unit'
export type JobCreateDelivery = 'online' | 'onsite'
export type JobCreateStatus = 'draft' | 'published'
export type JobCreateShareMode = 'default' | 'percent' | 'daily' | 'fixed'

export const jobCreateAccessSchema = z.object({
  can_manage_gross: z.boolean(),
  can_manage_own_course_pricing: z.boolean().optional(),
  regular_lecturer_percent: z.number().min(0).max(100).nullish(),
  senior_lecturer_percent: z.number().min(0).max(100).nullish(),
})
export type JobCreateAccess = z.infer<typeof jobCreateAccessSchema>

export const courseRunDefaultsSchema = z.object({
  course_run_id: z.uuid(),
  template_id: z.uuid().nullable().optional(),
  building_block_id: z.uuid().nullable().optional(),
  building_block_source_id: z.uuid().nullable().optional(),
  title: z.string().nullable().optional(),
  description: z.string().nullable().optional(),
  syllabus: z.string().nullable().optional(),
  prerequisites: z.string().nullable().optional(),
  organisation_id: z.uuid(),
  customer_name: z.string().default(''),
  delivery_type: z.enum(['online', 'onsite']),
  location: z.string().nullable().optional(),
  time_zone: z.string().min(1).max(128),
  topic_ids: z.array(z.uuid()).max(100),
  source_revision: z.string().min(1),
  sessions: z.array(
    z.object({
      source_course_session_id: z.uuid(),
      starts_at: z.string(),
      ends_at: z.string(),
    }),
  ),
  company_only_course: z.boolean(),
  has_company_lecturers: z.boolean(),
})
export type CourseRunDefaults = z.infer<typeof courseRunDefaultsSchema>

export interface JobCreateDraft {
  creationMode?: JobCreateMode
  organisationId: string
  customerName: string
  title: string
  description: string
  deliveryType: JobCreateDelivery
  location: string
  timeZone: string
  sessions: SlotDraft[]
  topicIds: string[]
  status: JobCreateStatus
  claimDeadline: string
  requiresContract: boolean
  terms: string
  ownLecturersOnly: boolean
  currency: JobCreateCurrency
  rateUnit: JobCreateRateUnit
  rate: string
  total: string
  shareMode: JobCreateShareMode
  shareValue: string
}

export function defaultTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin'
  } catch {
    return 'Europe/Berlin'
  }
}

export function createEmptyJobDraft(initialOrganisationId?: string | null): JobCreateDraft {
  const tomorrow = localDay(new Date(), 1)
  return {
    creationMode: 'capacity',
    organisationId: initialOrganisationId ?? '',
    customerName: '',
    title: '',
    description: '',
    deliveryType: 'online',
    location: '',
    timeZone: defaultTimeZone(),
    sessions: [localSlot(tomorrow)],
    topicIds: [],
    status: 'draft',
    claimDeadline: '',
    requiresContract: true,
    terms: '',
    ownLecturersOnly: false,
    currency: 'EUR',
    rateUnit: 'per_day',
    rate: '',
    total: '',
    shareMode: 'default',
    shareValue: '',
  }
}

export function draftFromCourseRunDefaults(defaults: CourseRunDefaults): JobCreateDraft {
  return {
    creationMode: 'capacity',
    organisationId: defaults.organisation_id,
    customerName: defaults.customer_name,
    title: defaults.title ?? '',
    description: defaults.description ?? '',
    deliveryType: defaults.delivery_type,
    location: defaults.location ?? '',
    timeZone: defaults.time_zone,
    sessions: [],
    topicIds: [...defaults.topic_ids],
    status: 'draft',
    claimDeadline: '',
    requiresContract: !defaults.company_only_course,
    terms: '',
    ownLecturersOnly: defaults.company_only_course,
    currency: 'EUR',
    rateUnit: 'per_day',
    rate: '',
    total: '',
    shareMode: 'default',
    shareValue: '',
  }
}

function parseMoneyNumber(raw: string, allowZero: boolean, label: string): number {
  const normalized = raw.trim().replace(',', '.')
  if (!/^\d{1,10}(?:\.\d{1,2})?$/.test(normalized)) {
    throw new Error(`${label} prüfen (max. 2 Nachkommastellen).`)
  }
  const value = Number(normalized)
  if (!Number.isFinite(value) || value > 9999999999.99 || (!allowZero && value <= 0)) {
    throw new Error(allowZero ? `${label} prüfen.` : `${label} muss größer als 0 sein.`)
  }
  return value
}

function parsePercentNumber(raw: string): number {
  const normalized = raw.trim().replace(',', '.')
  if (!/^\d{1,3}(?:\.\d{1,2})?$/.test(normalized)) {
    throw new Error('Plattformanteil in Prozent prüfen (0 bis 100).')
  }
  const value = Number(normalized)
  if (!Number.isFinite(value) || value < 0 || value > 100) {
    throw new Error('Plattformanteil muss zwischen 0 und 100 % liegen.')
  }
  return value
}

function assertValidTimeZone(zone: string): string {
  const trimmed = zone.trim()
  if (!trimmed || trimmed.length > 128) throw new Error('Zeitzone fehlt.')
  try {
    new Intl.DateTimeFormat('en-US', { timeZone: trimmed })
  } catch {
    throw new Error('Bitte eine gültige IANA-Zeitzone angeben (z. B. Europe/Berlin).')
  }
  return trimmed
}

function parseSessions(slots: readonly SlotDraft[], zone: string, nowMs: number) {
  if (!slots.length) throw new Error('Mindestens ein Termin ist erforderlich.')
  if (slots.length > 60) throw new Error('Maximal 60 Termine sind zulässig.')
  const parsed = slots.map((slot, index) => {
    const start = zonedInstant(slot.start, zone)
    const end = zonedInstant(slot.end, zone)
    if (!start || !end) {
      throw new Error(`Termin ${index + 1}: Datum oder Uhrzeit prüfen (Zeitzone ${zone}).`)
    }
    const startMs = Date.parse(start)
    const endMs = Date.parse(end)
    if (endMs <= startMs) {
      throw new Error(`Termin ${index + 1}: Ende muss nach dem Beginn liegen.`)
    }
    return { starts_at: start, ends_at: end, startMs, endMs }
  })
  parsed.sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs)
  if (parsed[0]!.startMs <= nowMs) {
    throw new Error('Der erste Termin muss in der Zukunft liegen.')
  }
  for (let i = 1; i < parsed.length; i++) {
    if (parsed[i]!.startMs < parsed[i - 1]!.endMs) {
      throw new Error('Termine dürfen sich zeitlich nicht überschneiden.')
    }
  }
  return parsed.map(({ starts_at, ends_at }) => ({ starts_at, ends_at }))
}

function parseDeadline(raw: string, zone: string, firstStartMs: number, nowMs: number): string | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  const instant = zonedInstant(trimmed, zone)
  if (!instant) throw new Error('Annahmefrist prüfen.')
  const ms = Date.parse(instant)
  if (ms <= nowMs || ms > firstStartMs) {
    throw new Error('Annahmefrist muss in der Zukunft und vor dem ersten Termin liegen.')
  }
  return instant
}

export function suggestedTotal(
  draft: JobCreateDraft,
  courseSessions: readonly { starts_at: string; ends_at: string }[],
  nowMs = Date.now(),
): number | null {
  const normalized = draft.rate.trim().replace(',', '.')
  if (!/^\d{1,10}(?:\.\d{1,2})?$/.test(normalized)) return null
  const rate = Number(normalized)
  if (!Number.isFinite(rate) || rate <= 0) return null
  if (draft.rateUnit === 'fixed_total') return rate
  try {
    const sessions = courseSessions.length
      ? courseSessions
      : parseSessions(draft.sessions, assertValidTimeZone(draft.timeZone), nowMs)
    const quote = scheduledRateQuote(
      rate,
      draft.rateUnit,
      sessions,
      draft.timeZone,
      templateTeachingUnitMinutes,
    )
    return quote && quote.total <= 9999999999.99 ? quote.total : null
  } catch {
    return null
  }
}

export type PreparedJobCreateRequest =
  | {
      rpc: 'create_job'
      args: {
        p_payload: JsonValue
      }
    }
  | {
      rpc: 'create_capacity_job'
      args: {
        p_payload: JsonValue
        p_capacity: 1
        p_organisation_id: string | null
        p_platform_percent: number | null
      }
    }
  | {
      rpc: 'create_commission_job'
      args: {
        p_payload: JsonValue
        p_organisation_id: string | null
        p_platform_percent: number | null
      }
    }
  | {
      rpc: 'create_course_run_job'
      args: {
        p_course_run_id: string
        p_payload: JsonValue
        p_platform_percent: number | null
      }
    }
  | {
      rpc: 'create_training_offer_from_preset'
      args: {
        p_course_run_id: string
        p_payload: JsonValue
        p_platform_percent: number | null
        p_preset_id: string
        p_preset_revision: number
      }
    }

function usesGrossModel(draft: JobCreateDraft, access: JobCreateAccess, mode?: JobCreateMode): boolean {
  if (draft.ownLecturersOnly) return false
  if (mode === 'standard') return false
  if (access.can_manage_gross) return true
  return Boolean(access.can_manage_own_course_pricing && draft.shareMode !== 'default')
}

function buildCommercialFields(
  draft: JobCreateDraft,
  access: JobCreateAccess,
  mode?: JobCreateMode,
): { fields: Record<string, JsonValue>; platformPercent: number | null; gross: boolean } {
  const gross = usesGrossModel(draft, access, mode)
  const rate = parseMoneyNumber(draft.rate, !gross, gross ? 'Kundenpreis je Einheit' : 'Honorar je Einheit')
  const totalRaw = draft.rateUnit === 'fixed_total' ? draft.rate : draft.total || draft.rate
  const total = parseMoneyNumber(totalRaw, !gross, gross ? 'Kundenpreis gesamt' : 'Gesamthonorar')
  if (draft.rateUnit === 'fixed_total' && rate !== total) {
    throw new Error('Bei Pauschalvergütung müssen Einheitspreis und Gesamtpreis übereinstimmen.')
  }
  const fields: Record<string, JsonValue> = {
    currency: draft.currency,
    rate_unit: draft.rateUnit,
  }
  if (!gross) {
    fields.amount = rate
    fields.total_amount = total
    return { fields, platformPercent: null, gross: false }
  }
  fields.gross_amount = rate
  fields.gross_total_amount = total
  if (draft.shareMode === 'default') {
    if (!access.can_manage_gross) {
      throw new Error('Bitte einen Plattformanteil angeben.')
    }
    return { fields, platformPercent: null, gross: true }
  }
  if (draft.shareMode === 'percent') {
    return { fields, platformPercent: parsePercentNumber(draft.shareValue), gross: true }
  }
  if (draft.shareMode === 'daily') {
    fields.platform_share_per_teaching_day = parseMoneyNumber(
      draft.shareValue,
      true,
      'Plattformanteil je Unterrichtstag',
    )
    return { fields, platformPercent: null, gross: true }
  }
  fields.platform_share_fixed_total = parseMoneyNumber(draft.shareValue, true, 'Fester Plattformanteil')
  return { fields, platformPercent: null, gross: true }
}

export function buildStandaloneJobRequest(
  draft: JobCreateDraft,
  access: JobCreateAccess,
  nowMs = Date.now(),
): PreparedJobCreateRequest {
  const mode: JobCreateMode = draft.creationMode ?? 'capacity'
  const title = draft.title.trim()
  if (!title || title.length > 200) throw new Error('Titel prüfen (1 bis 200 Zeichen).')
  if (draft.description.length > 12000) throw new Error('Beschreibung ist zu lang (max. 12.000 Zeichen).')
  if (draft.location.length > 500) throw new Error('Ort ist zu lang (max. 500 Zeichen).')
  const orgId = draft.organisationId.trim()
  const customerName = draft.customerName.trim()
  if (orgId) {
    z.uuid().parse(orgId)
  } else if (!customerName || customerName.length > 200) {
    throw new Error('Bitte eine Organisation auswählen oder einen Kundennamen eingeben (max. 200 Zeichen).')
  }
  if (mode === 'standard' && draft.ownLecturersOnly) {
    throw new Error('Standardaufträge (Netto) unterstützen keine rein interne Vergabe.')
  }
  if (
    mode === 'commission' &&
    !draft.ownLecturersOnly &&
    !access.can_manage_gross &&
    !access.can_manage_own_course_pricing
  ) {
    throw new Error('Provisionsaufträge erfordern die Berechtigung für Bruttopreise.')
  }
  if (draft.ownLecturersOnly && !orgId) {
    throw new Error('Für rein interne Aufträge muss eine bestehende Organisation ausgewählt werden.')
  }
  const timeZone = assertValidTimeZone(draft.timeZone)
  const sessions = parseSessions(draft.sessions, timeZone, nowMs)
  const firstStartMs = Date.parse(sessions[0]!.starts_at)
  const claimDeadline = parseDeadline(draft.claimDeadline, timeZone, firstStartMs, nowMs)
  if (draft.topicIds.length > 100) throw new Error('Maximal 100 Themen sind zulässig.')

  const payload: Record<string, JsonValue> = {
    title,
    description: draft.description,
    delivery_type: draft.deliveryType,
    location: draft.location,
    time_zone: timeZone,
    sessions,
    topic_ids: [...draft.topicIds],
    status: draft.status,
    claim_deadline: claimDeadline,
  }
  if (!orgId) payload.customer_name = customerName

  let platformPercent: number | null = null
  if (draft.ownLecturersOnly) {
    const terms = draft.terms.trim() || 'Accepted lecturer assignment terms.'
    if (terms.length > 12000) throw new Error('Bedingungen sind zu lang (max. 12.000 Zeichen).')
    payload.own_lecturers_only = true
    payload.currency = 'EUR'
    payload.rate_unit = 'fixed_total'
    payload.gross_amount = 0
    payload.gross_total_amount = 0
    payload.requires_contract = false
    payload.terms = terms
  } else {
    const pricing = buildCommercialFields(draft, access, mode)
    Object.assign(payload, pricing.fields)
    platformPercent = pricing.platformPercent
    payload.requires_contract = draft.requiresContract
    const terms = draft.terms.trim() || (pricing.gross ? 'Accepted lecturer assignment terms.' : '')
    if (terms.length > 12000) throw new Error('Bedingungen sind zu lang (max. 12.000 Zeichen).')
    payload.terms = terms
  }

  if (mode === 'standard') {
    if (orgId) payload.organisation_id = orgId
    return { rpc: 'create_job', args: { p_payload: payload } }
  }
  if (mode === 'commission') {
    return {
      rpc: 'create_commission_job',
      args: {
        p_payload: payload,
        p_organisation_id: orgId || null,
        p_platform_percent: platformPercent,
      },
    }
  }
  return {
    rpc: 'create_capacity_job',
    args: {
      p_payload: payload,
      p_capacity: 1,
      p_organisation_id: orgId || null,
      p_platform_percent: platformPercent,
    },
  }
}

export function buildCourseRunJobRequest(
  draft: JobCreateDraft,
  defaults: CourseRunDefaults,
  access: JobCreateAccess,
  appliedPreset: CommercialPreset | null,
  nowMs = Date.now(),
): PreparedJobCreateRequest {
  const title = draft.title.trim()
  if (!title || title.length > 200) throw new Error('Titel prüfen (1 bis 200 Zeichen).')
  if (draft.description.length > 12000) throw new Error('Beschreibung ist zu lang (max. 12.000 Zeichen).')
  if (draft.terms.length > 10000) throw new Error('Bedingungen sind zu lang (max. 10.000 Zeichen).')
  if (!defaults.sessions.length) throw new Error('Dieser Kursdurchlauf hat noch keine Termine.')
  const firstStartMs = Date.parse(defaults.sessions[0]!.starts_at)
  if (!Number.isFinite(firstStartMs) || firstStartMs <= nowMs) {
    throw new Error('Der erste Termin dieses Kursdurchlaufs liegt in der Vergangenheit.')
  }
  const claimDeadline = parseDeadline(draft.claimDeadline, defaults.time_zone, firstStartMs, nowMs)
  const internal = defaults.company_only_course || draft.ownLecturersOnly
  if (internal && !defaults.has_company_lecturers) {
    throw new Error('Für diesen Kunden sind keine eigenen Dozierenden hinterlegt.')
  }
  if (!internal && defaults.company_only_course) {
    throw new Error('Interne Kurse können nur für eigene Dozierende ausgeschrieben werden.')
  }

  const payload: Record<string, JsonValue> = {
    source_revision: defaults.source_revision,
    title,
    description: draft.description,
    terms: draft.terms,
    status: draft.status,
    claim_deadline: claimDeadline,
  }
  if (internal) {
    payload.own_lecturers_only = true
    return {
      rpc: 'create_course_run_job',
      args: {
        p_course_run_id: defaults.course_run_id,
        p_payload: payload,
        p_platform_percent: null,
      },
    }
  }

  const pricing = buildCommercialFields(draft, access)
  Object.assign(payload, pricing.fields)
  payload.requires_contract = draft.requiresContract
  if (appliedPreset) {
    if (!pricing.gross || !access.can_manage_gross) {
      throw new Error('Kundenvorlagen erfordern die Berechtigung für Bruttopreise.')
    }
    if (appliedPreset.currency !== draft.currency) {
      throw new Error('Die Währung stimmt nicht mit der ausgewählten Kundenvorlage überein.')
    }
    return {
      rpc: 'create_training_offer_from_preset',
      args: {
        p_course_run_id: defaults.course_run_id,
        p_payload: payload,
        p_platform_percent: pricing.platformPercent,
        p_preset_id: appliedPreset.id,
        p_preset_revision: appliedPreset.revision,
      },
    }
  }
  return {
    rpc: 'create_course_run_job',
    args: {
      p_course_run_id: defaults.course_run_id,
      p_payload: payload,
      p_platform_percent: pricing.platformPercent,
    },
  }
}

export async function loadCourseRunJobDefaults(
  rpc: ScopedRpc,
  courseRunId: string,
): Promise<CourseRunDefaults> {
  const id = z.uuid().parse(courseRunId)
  return courseRunDefaultsSchema.parse(await rpc('course_run_job_defaults', { p_course_run_id: id }))
}

export async function loadJobCreateAccess(rpc: ScopedRpc): Promise<JobCreateAccess> {
  return jobCreateAccessSchema.parse(await rpc('commission_access', {}))
}

export async function submitJobCreateRequest(
  rpc: ScopedRpc,
  prepared: PreparedJobCreateRequest,
  key: Retry,
): Promise<string> {
  const result =
    prepared.rpc === 'create_job'
      ? await rpc('create_job', prepared.args)
      : prepared.rpc === 'create_capacity_job'
        ? await rpc('create_capacity_job', { ...prepared.args, p_request_id: key(prepared.args) })
        : prepared.rpc === 'create_commission_job'
          ? await rpc('create_commission_job', { ...prepared.args, p_client_id: key(prepared.args) })
          : prepared.rpc === 'create_training_offer_from_preset'
            ? await rpc('create_training_offer_from_preset', {
                ...prepared.args,
                p_client_id: key(prepared.args),
              })
            : await rpc('create_course_run_job', { ...prepared.args, p_client_id: key(prepared.args) })
  return z.uuid().parse(result)
}

export const offerCreatorDraftSummarySchema = z.object({
  id: z.uuid(),
  revision: z.number().int().positive(),
  updated_at: z.string(),
  title: z.string(),
  state: z.enum(['editing', 'created', 'discarded']),
  job_id: z.uuid().nullable(),
  payload: z.record(z.string(), z.unknown()).nullable(),
})
export type OfferCreatorDraft = z.infer<typeof offerCreatorDraftSummarySchema>

/** Lists saved offer creator drafts via `training_offer_creator_drafts` (in `rpc-map.ts`). */
export async function listOfferCreatorDrafts(
  rpc: ScopedRpc,
  courseRunId: string | null,
): Promise<OfferCreatorDraft[]> {
  const runId = courseRunId ? z.uuid().parse(courseRunId) : null
  const raw = await rpc('training_offer_creator_drafts', {
    p_course_run_id: runId,
    p_draft_id: null,
  })
  return z.array(offerCreatorDraftSummarySchema).parse(raw)
}

/** Loads a single saved offer creator draft with payload via `training_offer_creator_drafts`. */
export async function loadOfferCreatorDraft(
  rpc: ScopedRpc,
  courseRunId: string | null,
  draftId: string,
): Promise<OfferCreatorDraft | null> {
  const runId = courseRunId ? z.uuid().parse(courseRunId) : null
  const id = z.uuid().parse(draftId)
  const raw = await rpc('training_offer_creator_drafts', {
    p_course_run_id: runId,
    p_draft_id: id,
  })
  const rows = z.array(offerCreatorDraftSummarySchema).parse(raw)
  return rows[0] ?? null
}

/** Saves, duplicates, or discards a creator draft via `training_offer_creator_draft_action`. */
export async function saveOfferCreatorDraft(
  rpc: ScopedRpc,
  input: {
    courseRunId: string | null
    draftId: string
    expectedRevision: number
    payload: Record<string, JsonValue>
  },
): Promise<OfferCreatorDraft> {
  const raw = await rpc('training_offer_creator_draft_action', {
    p_course_run_id: input.courseRunId ? z.uuid().parse(input.courseRunId) : null,
    p_draft_id: z.uuid().parse(input.draftId),
    p_expected_revision: input.expectedRevision,
    p_action: 'save',
    p_payload: input.payload,
  })
  return offerCreatorDraftSummarySchema.parse(raw)
}

export async function duplicateOfferCreatorDraft(
  rpc: ScopedRpc,
  input: {
    courseRunId: string | null
    draftId: string
    expectedRevision: number
    newDraftId: string
  },
): Promise<OfferCreatorDraft> {
  const raw = await rpc('training_offer_creator_draft_action', {
    p_course_run_id: input.courseRunId ? z.uuid().parse(input.courseRunId) : null,
    p_draft_id: z.uuid().parse(input.draftId),
    p_expected_revision: input.expectedRevision,
    p_action: 'duplicate',
    p_payload: { new_id: z.uuid().parse(input.newDraftId) },
  })
  return offerCreatorDraftSummarySchema.parse(raw)
}

export async function discardOfferCreatorDraft(
  rpc: ScopedRpc,
  input: {
    courseRunId: string | null
    draftId: string
    expectedRevision: number
  },
): Promise<OfferCreatorDraft> {
  const raw = await rpc('training_offer_creator_draft_action', {
    p_course_run_id: input.courseRunId ? z.uuid().parse(input.courseRunId) : null,
    p_draft_id: z.uuid().parse(input.draftId),
    p_expected_revision: input.expectedRevision,
    p_action: 'discard',
    p_payload: {},
  })
  return offerCreatorDraftSummarySchema.parse(raw)
}

export function serializeOfferCreatorDraft(
  draft: JobCreateDraft,
  appliedPreset: CommercialPreset | null,
  sourceRevision: string | null,
): Record<string, JsonValue> {
  return {
    values: {
      title: draft.title.slice(0, 200),
      description: draft.description,
      customer_name: draft.customerName,
      organisation_id: draft.organisationId,
      delivery_type: draft.deliveryType,
      location: draft.location,
      time_zone: draft.timeZone,
      sessions: draft.sessions.map((slot) => ({ start: slot.start, end: slot.end })),
      topic_ids: [...draft.topicIds],
      status: draft.status,
      claim_deadline: draft.claimDeadline,
      requires_contract: draft.requiresContract,
      terms: draft.terms,
      currency: draft.currency,
      rate_unit: draft.rateUnit,
      rate: draft.rate,
      total: draft.total,
      creation_mode: draft.creationMode ?? 'capacity',
    },
    commission: {
      mode: draft.shareMode,
      value: draft.shareValue,
    },
    internal_only: draft.ownLecturersOnly,
    preset: appliedPreset
      ? {
          id: appliedPreset.id,
          revision: appliedPreset.revision,
          name: appliedPreset.name,
          currency: appliedPreset.currency,
        }
      : null,
    source_revision: sourceRevision,
  }
}

export function applyOfferCreatorDraftPayload(
  base: JobCreateDraft,
  payload: Record<string, unknown> | null,
): { draft: JobCreateDraft; presetId: string } {
  if (!payload) return { draft: { ...base }, presetId: '' }
  const values =
    typeof payload.values === 'object' && payload.values !== null
      ? (payload.values as Record<string, unknown>)
      : {}
  const commission =
    typeof payload.commission === 'object' && payload.commission !== null
      ? (payload.commission as Record<string, unknown>)
      : {}
  const presetObj =
    typeof payload.preset === 'object' && payload.preset !== null
      ? (payload.preset as Record<string, unknown>)
      : null
  const next: JobCreateDraft = { ...base }
  const str = (key: string) => (typeof values[key] === 'string' ? values[key] : undefined)
  const title = str('title')
  if (title !== undefined) next.title = title
  const description = str('description')
  if (description !== undefined) next.description = description
  const customerName = str('customer_name')
  if (customerName !== undefined) next.customerName = customerName
  const organisationId = str('organisation_id')
  if (organisationId !== undefined && !base.organisationId) next.organisationId = organisationId
  const delivery = str('delivery_type')
  if (delivery === 'online' || delivery === 'onsite') next.deliveryType = delivery
  const location = str('location')
  if (location !== undefined) next.location = location
  const timeZone = str('time_zone')
  if (timeZone) next.timeZone = timeZone
  if (Array.isArray(values.sessions)) {
    const parsedSlots = values.sessions
      .filter(
        (item): item is { start: string; end: string } =>
          typeof item === 'object' &&
          item !== null &&
          typeof (item as { start?: unknown }).start === 'string' &&
          typeof (item as { end?: unknown }).end === 'string',
      )
      .map((slot) => ({ start: slot.start, end: slot.end }))
    if (parsedSlots.length) next.sessions = parsedSlots
  }
  if (Array.isArray(values.topic_ids)) {
    next.topicIds = values.topic_ids.filter((id): id is string => typeof id === 'string').slice(0, 20)
  }
  const status = str('status')
  if (status === 'draft' || status === 'published') next.status = status
  const claimDeadline = str('claim_deadline')
  if (claimDeadline !== undefined) next.claimDeadline = claimDeadline
  if (typeof values.requires_contract === 'boolean') next.requiresContract = values.requires_contract
  const terms = str('terms')
  if (terms !== undefined) next.terms = terms
  const currency = str('currency')
  if (currency === 'EUR' || currency === 'AUD' || currency === 'USD' || currency === 'CHF') {
    next.currency = currency
  }
  const rateUnit = str('rate_unit')
  if (
    rateUnit === 'fixed_total' ||
    rateUnit === 'per_day' ||
    rateUnit === 'per_hour' ||
    rateUnit === 'per_teaching_unit'
  ) {
    next.rateUnit = rateUnit
  }
  const rate = str('rate')
  if (rate !== undefined) next.rate = rate
  const total = str('total')
  if (total !== undefined) next.total = total
  const mode = str('creation_mode')
  if (mode === 'capacity' || mode === 'standard' || mode === 'commission') {
    next.creationMode = mode
  }
  if (typeof payload.internal_only === 'boolean') {
    next.ownLecturersOnly = payload.internal_only
  }
  if (
    commission.mode === 'default' ||
    commission.mode === 'percent' ||
    commission.mode === 'daily' ||
    commission.mode === 'fixed'
  ) {
    next.shareMode = commission.mode
  }
  if (typeof commission.value === 'string') next.shareValue = commission.value
  const presetId = presetObj && typeof presetObj.id === 'string' ? presetObj.id : ''
  return { draft: next, presetId }
}

export interface JobQuotePreviewComponent {
  label: string
  basisLabel: string
  treatmentLabel: string
  rate: string
}

export interface JobQuotePreview {
  currency: JobCreateCurrency
  grossMode: boolean
  baseTotal: number | null
  suggestedBaseTotal: number | null
  estimatedLecturer: number | null
  estimatedPlatform: number | null
  shareHint: string
  teachingDays: number | null
  unitCountLabel: string | null
  presetName: string | null
  presetUnitMinutes: number | null
  presetComponents: JobQuotePreviewComponent[]
}

function parseOptionalDecimal(raw: string): number | null {
  const normalized = raw.trim().replace(',', '.')
  if (!/^\d{1,10}(?:\.\d{1,2})?$/.test(normalized)) return null
  const value = Number(normalized)
  return Number.isFinite(value) ? value : null
}

export function buildJobQuotePreview(
  draft: JobCreateDraft,
  access: JobCreateAccess,
  appliedPreset: CommercialPreset | null,
  courseSessions: readonly { starts_at: string; ends_at: string }[],
  nowMs = Date.now(),
): JobQuotePreview | null {
  if (draft.ownLecturersOnly) return null
  const mode = draft.creationMode ?? 'capacity'
  const grossMode = usesGrossModel(draft, access, mode)
  const rate = parseOptionalDecimal(draft.rate)
  const totalInput = draft.rateUnit === 'fixed_total' ? rate : parseOptionalDecimal(draft.total)
  const suggestedBaseTotal = suggestedTotal(draft, courseSessions, nowMs)
  let teachingDays: number | null = null
  let unitCountLabel: string | null = null
  if (draft.rateUnit === 'fixed_total') {
    unitCountLabel = 'Pauschale'
  } else if (rate !== null && rate > 0) {
    try {
      const sessions = courseSessions.length
        ? courseSessions
        : parseSessions(draft.sessions, assertValidTimeZone(draft.timeZone), nowMs)
      const quote = scheduledRateQuote(
        rate,
        draft.rateUnit,
        sessions,
        draft.timeZone,
        templateTeachingUnitMinutes,
      )
      if (quote) {
        if (draft.rateUnit === 'per_day') {
          teachingDays = quote.quantity
          unitCountLabel = `${quote.quantity} Unterrichtstag(e)`
        } else if (draft.rateUnit === 'per_hour') {
          unitCountLabel = `${quote.quantity} Std.`
        } else {
          unitCountLabel = `${quote.quantity} UE (${templateTeachingUnitMinutes} Min.)`
        }
      }
    } catch {
      // Incomplete schedule; still show numeric preview from entered total.
    }
  }
  const baseTotal = totalInput ?? suggestedBaseTotal
  const presetComponents = (appliedPreset?.configuration.components ?? []).map((component) => ({
    label: component.label || kindNames[component.kind],
    basisLabel: basisNames[component.basis],
    treatmentLabel: treatmentNames[component.treatment],
    rate: component.customer_rate,
  }))
  if (baseTotal === null && !presetComponents.length) return null

  let estimatedPlatform: number | null = null
  let estimatedLecturer: number | null = null
  let shareHint = ''
  if (grossMode && baseTotal !== null) {
    if (draft.shareMode === 'percent') {
      const pct = parseOptionalDecimal(draft.shareValue)
      if (pct !== null && pct >= 0 && pct <= 100) {
        estimatedPlatform = Math.round(baseTotal * pct) / 100
        estimatedLecturer = Math.round((baseTotal - estimatedPlatform) * 100) / 100
        shareHint = `${pct} % Plattformanteil`
      }
    } else if (draft.shareMode === 'fixed') {
      const fixed = parseOptionalDecimal(draft.shareValue)
      if (fixed !== null && fixed >= 0 && fixed <= baseTotal) {
        estimatedPlatform = fixed
        estimatedLecturer = Math.round((baseTotal - fixed) * 100) / 100
        shareHint = `Fester Anteil (${fixed} ${draft.currency})`
      }
    } else if (draft.shareMode === 'daily') {
      const perDay = parseOptionalDecimal(draft.shareValue)
      if (perDay !== null && teachingDays !== null && draft.rateUnit === 'per_day') {
        const computedShare = Math.round(perDay * teachingDays * 100) / 100
        if (computedShare <= baseTotal) {
          estimatedPlatform = computedShare
          estimatedLecturer = Math.round((baseTotal - computedShare) * 100) / 100
          shareHint = `${perDay} ${draft.currency} × ${teachingDays} Tag(e)`
        }
      } else if (perDay !== null) {
        shareHint = `${perDay} ${draft.currency} je Unterrichtstag`
      }
    } else {
      const regular = access.regular_lecturer_percent
      const senior = access.senior_lecturer_percent
      if (typeof regular === 'number') {
        shareHint =
          typeof senior === 'number' && senior !== regular
            ? `Standardregel (${regular} % / ${senior} % für Lehrkräfte)`
            : `Standardregel (${regular} % für Lehrkräfte)`
      } else {
        shareHint = 'Standardregel (wird serverseitig berechnet)'
      }
    }
  } else if (!grossMode && baseTotal !== null) {
    estimatedLecturer = baseTotal
    shareHint = 'Netto-Honorar für Lehrkräfte'
  }

  return {
    currency: draft.currency,
    grossMode,
    baseTotal,
    suggestedBaseTotal,
    estimatedLecturer,
    estimatedPlatform,
    shareHint,
    teachingDays,
    unitCountLabel,
    presetName: appliedPreset?.name ?? null,
    presetUnitMinutes: appliedPreset?.configuration.unit_minutes ?? null,
    presetComponents,
  }
}

export function jobCreateErrorMessage(reason: unknown): string {
  const code = typeof reason === 'object' && reason !== null && 'code' in reason ? String(reason.code) : ''
  if (accessDenied(reason)) return 'Keine Berechtigung zum Erstellen dieses Auftrags.'
  if (code === '409' || code === '40001' || code === 'PT409') {
    return 'Kursdaten oder Vorlage haben sich geändert. Bitte neu laden und erneut prüfen.'
  }
  if (code === '429' || code === 'PT429') {
    return 'Zu viele Erstellversuche in kurzer Zeit. Bitte kurz warten.'
  }
  if (code === '22023' || code === '400') {
    return 'Auftrag konnte nicht erstellt werden. Bitte alle Pflichtfelder, Termine und Beträge prüfen.'
  }
  if (reason instanceof Error && reason.message && !/^[a-z_]+$/.test(reason.message)) {
    return reason.message
  }
  return 'Auftrag konnte nicht erstellt werden. Bitte Eingaben prüfen.'
}
