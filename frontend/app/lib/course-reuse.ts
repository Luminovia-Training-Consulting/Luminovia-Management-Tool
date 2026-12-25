import { format } from 'date-fns'
import { z } from 'zod'
import type { CopyTrainingCourseInput } from '../../shared/generated/rust'
import { dateTimeRange, validZone } from '../../shared/courses/dates'
import type { CourseDetail } from './course-library'
import { money } from './format-cache'
import { scopedRpc, type RequestContext } from './scoped-rpc'

const uuid = z.uuid()
const isoDatePattern = /^\d{4}-\d{2}-\d{2}$/
const sha256Pattern = /^[a-f0-9]{64}$/

export const templateModeSchema = z.enum(['reuse', 'copy', 'blank'])
export const scheduleModeSchema = z.enum(['same', 'shift', 'none'])
export type TemplateMode = z.infer<typeof templateModeSchema>
export type ScheduleMode = z.infer<typeof scheduleModeSchema>

export type CopyOptions = {
  template: TemplateMode
  title: string
  schedule: ScheduleMode
  first_day: string
  delivery: boolean
  venue: boolean
  preparation: boolean
  contact: boolean
  materials: boolean
  offer_id: string | null
  offer_requirements: boolean
}

export const copyOfferOptionSchema = z.object({
  id: uuid,
  title: z.string(),
  currency: z.string(),
})
export const copyOfferOptionsSchema = z.array(copyOfferOptionSchema)
export type CopyOfferOption = z.infer<typeof copyOfferOptionSchema>

export const copySessionPreviewSchema = z.object({
  starts_at: z.string(),
  ends_at: z.string(),
  override: z.unknown().optional(),
})

export const copyOfferPreviewSchema = z.object({
  title: z.string(),
  currency: z.string(),
  base_total: z.union([z.number(), z.string()]),
  requirements: z.boolean(),
})

export const copyPlanSchema = z.object({
  source_run_id: uuid.optional(),
  organisation_id: uuid.nullable().optional(),
  teaching_language: z.string().nullable().optional(),
  title: z.string(),
  revision: z.string().regex(sha256Pattern),
  time_zone: z.string(),
  sessions: z.array(copySessionPreviewSchema).max(60),
  structured_delivery: z.boolean(),
  preparation_count: z.number().int().nonnegative(),
  material_count: z.number().int().nonnegative(),
  contact: z.boolean(),
  offer: copyOfferPreviewSchema.nullable().optional(),
})
export type CopyPlan = z.infer<typeof copyPlanSchema>

export const copySaveResponseSchema = z.object({
  course_run_id: uuid,
})

export type CourseReuseErrorKind = 'stale' | 'invalidTime' | 'failed'

export const templateModeLabels: Record<TemplateMode, string> = {
  reuse: 'Bestehende Vorlage verknüpfen',
  copy: 'Kursinhalt in eine neue Vorlage kopieren',
  blank: 'Leere Vorlage anlegen',
}

export const scheduleModeLabels: Record<ScheduleMode, string> = {
  same: 'Termine beibehalten',
  shift: 'Termine ab einem neuen Startdatum verschieben',
  none: 'Entwurf ohne Termine',
}

export const courseReuseErrorMessages: Record<CourseReuseErrorKind, string> = {
  stale: 'Die Kursdaten haben sich geändert. Erstelle eine neue Vorschau.',
  invalidTime:
    'Mindestens ein verschobener Termin fällt in eine Zeitumstellung oder überschneidet sich. Wähle ein anderes Startdatum.',
  failed:
    'Die Kurskopie konnte nicht vorbereitet oder gespeichert werden. Prüfe die Auswahl und versuche es erneut.',
}

export function defaultCopyOptions(
  course: Pick<CourseDetail, 'course_sessions'>,
  initialTitle: string,
): CopyOptions {
  return {
    template: 'reuse',
    title: initialTitle,
    schedule: course.course_sessions.length > 0 ? 'same' : 'none',
    first_day: '',
    delivery: true,
    venue: false,
    contact: false,
    preparation: false,
    materials: false,
    offer_id: null,
    offer_requirements: false,
  }
}

export function todayInTimeZone(timeZone: string | null | undefined, now = new Date()): string {
  if (timeZone && validZone(timeZone)) {
    try {
      const parts = new Intl.DateTimeFormat('en-CA', {
        timeZone,
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
      }).formatToParts(now)
      const year = parts.find((part) => part.type === 'year')?.value
      const month = parts.find((part) => part.type === 'month')?.value
      const day = parts.find((part) => part.type === 'day')?.value
      if (year && month && day) return `${year}-${month}-${day}`
    } catch {
      // Fall through to local calendar date.
    }
  }
  return format(now, 'yyyy-MM-dd')
}

export function normalizeCopyOptions(
  options: CopyOptions,
  hasOrganisation: boolean,
  hasSessions: boolean,
): CopyOptions {
  const schedule: ScheduleMode = hasSessions ? options.schedule : 'none'
  const delivery = options.delivery
  const offerId = schedule === 'none' ? null : options.offer_id || null
  return {
    template: options.template,
    title: options.title,
    schedule,
    first_day: schedule === 'shift' ? options.first_day : '',
    delivery,
    venue: delivery && hasOrganisation ? options.venue : false,
    preparation: options.preparation,
    contact: hasOrganisation ? options.contact : false,
    materials: hasOrganisation ? options.materials : false,
    offer_id: offerId,
    offer_requirements: offerId ? options.offer_requirements : false,
  }
}

export function buildCopyOptionsPayload(options: CopyOptions): Record<string, unknown> {
  return {
    template: options.template,
    title: options.template === 'reuse' ? null : options.title.trim(),
    schedule: options.schedule,
    first_day: options.schedule === 'shift' ? options.first_day.trim() : null,
    delivery: options.delivery,
    venue: options.delivery ? options.venue : false,
    preparation: options.preparation,
    contact: options.contact,
    materials: options.materials,
    offer_id: options.schedule === 'none' ? null : options.offer_id || null,
    offer_requirements:
      options.schedule !== 'none' && Boolean(options.offer_id) ? options.offer_requirements : false,
  }
}

export function buildCopyRpcArgs(
  sourceRunId: string,
  action: 'options' | 'preview' | 'save',
  options?: CopyOptions,
  expectedRevision?: string | null,
  requestId?: string | null,
): CopyTrainingCourseInput {
  const validatedSource = uuid.parse(sourceRunId)
  if (action === 'options') {
    return {
      p_source_run_id: validatedSource,
      p_action: 'options',
      p_options: {},
      p_expected_revision: null,
      p_request_id: null,
    }
  }
  if (!options) throw new Error('missing_copy_options')
  if (action === 'save') {
    if (!expectedRevision || !sha256Pattern.test(expectedRevision)) throw new Error('invalid_revision')
    return {
      p_source_run_id: validatedSource,
      p_action: 'save',
      p_options: buildCopyOptionsPayload(options) as CopyTrainingCourseInput['p_options'],
      p_expected_revision: expectedRevision,
      p_request_id: uuid.parse(requestId),
    }
  }
  return {
    p_source_run_id: validatedSource,
    p_action: 'preview',
    p_options: buildCopyOptionsPayload(options) as CopyTrainingCourseInput['p_options'],
    p_expected_revision: null,
    p_request_id: null,
  }
}

export function canRequestCourseCopyPreview(options: CopyOptions, minFirstDay?: string): boolean {
  if (options.template !== 'reuse') {
    const trimmed = options.title.trim()
    if (trimmed.length < 1 || trimmed.length > 200) return false
  }
  if (options.schedule === 'shift') {
    const day = options.first_day.trim()
    if (!isoDatePattern.test(day)) return false
    if (minFirstDay && isoDatePattern.test(minFirstDay) && day < minFirstDay) return false
  }
  return true
}

export function classifyCourseReuseError(error: unknown, schedule?: ScheduleMode): CourseReuseErrorKind {
  const record = typeof error === 'object' && error !== null ? (error as Record<string, unknown>) : null
  const code = typeof record?.code === 'string' ? record.code : ''
  const status = typeof record?.status === 'number' ? record.status : undefined
  const message =
    error instanceof Error ? error.message : typeof record?.message === 'string' ? record.message : ''
  const details = typeof record?.details === 'string' ? record.details : ''
  const combined = `${message} ${details}`.toLowerCase()
  if (code === 'PT409' || code === '40001' || code === 'revision_conflict' || status === 409) {
    return 'stale'
  }
  if (
    /shifted course session|copied schedule|zeitumstellung|überschneid|overlap|ambiguous|nonexistent/.test(
      combined,
    )
  ) {
    return 'invalidTime'
  }
  if (
    schedule === 'shift' &&
    (code === '22023' || code === 'PT400' || code === 'invalid_arguments' || status === 400)
  ) {
    return 'invalidTime'
  }
  return 'failed'
}

export function formatOfferReviewSummary(offer: NonNullable<CopyPlan['offer']>): string {
  return `Neuer Angebotsentwurf · ${offer.title} · ${money(offer.base_total, offer.currency)} Grundhonorar für den Kunden`
}

export function formatCopySessionRange(
  session: { starts_at: string; ends_at: string },
  timeZone: string,
): string {
  return dateTimeRange(session.starts_at, session.ends_at, 'de-DE', timeZone)
}

export async function loadCourseReuseOffers(
  ctx: RequestContext,
  sourceRunId: string,
): Promise<CopyOfferOption[]> {
  const args = buildCopyRpcArgs(sourceRunId, 'options')
  const raw = await scopedRpc(ctx, 'copy_training_course', args)
  return copyOfferOptionsSchema.parse(raw)
}

export async function previewCourseCopy(
  ctx: RequestContext,
  sourceRunId: string,
  options: CopyOptions,
): Promise<CopyPlan> {
  const args = buildCopyRpcArgs(sourceRunId, 'preview', options)
  const raw = await scopedRpc(ctx, 'copy_training_course', args)
  return copyPlanSchema.parse(raw)
}

export async function commitCourseCopy(
  ctx: RequestContext,
  sourceRunId: string,
  options: CopyOptions,
  expectedRevision: string,
  requestId: string,
): Promise<string> {
  const args = buildCopyRpcArgs(sourceRunId, 'save', options, expectedRevision, requestId)
  const raw = await scopedRpc(ctx, 'copy_training_course', args)
  return copySaveResponseSchema.parse(raw).course_run_id.toLowerCase()
}
