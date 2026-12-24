import type { CourseLibraryInput, CourseLibraryRunsPage } from '../../shared/generated/rust'
import { classifyCourseOffer, type CourseOfferGroup } from '../../shared/courses/course-offer-status'
import { z } from 'zod'
import { instant, positiveInt, uuid as id } from '../../shared/wire/zod-primitives'
import { deCollator, formatCurrencyDe, getDateTimeFormatter } from './format-cache'
import { fold } from './utils'

export type { CourseLibraryInput, CourseLibraryRunsPage }
export const coursePageSize = 50
export const courseTemplateContentSchema = z.object({
  title: z.string().nullable(),
  description: z.string().nullable(),
  syllabus: z.string().nullable().optional(),
  prerequisites: z.string().nullable().optional(),
  exam_required: z.boolean(),
  archived_at: instant.nullable().optional(),
})
export const courseOrderSchema = z.object({
  id,
  title: z.string(),
  status: z.string(),
  company_internal: z.boolean(),
  capacity: positiveInt.optional(),
  claim_deadline: instant.nullish(),
  first_session: z.array(z.object({ starts_at: instant })).optional(),
  job_claims: z
    .array(
      z.object({
        status: z.literal('confirmed'),
        lecturer_id: id.optional(),
        profiles: z.object({ display_name: z.string() }).nullable(),
      }),
    )
    .optional(),
})
export const courseCardReadinessBundleSchema = z.object({
  id,
  title: z.string(),
  percentage: z.number().min(0).max(100),
  completed_count: z.number().int().nonnegative(),
  applicable_count: z.number().int().positive(),
})
export type CourseCardReadinessBundle = z.infer<typeof courseCardReadinessBundleSchema>
const topic = z.object({ id: z.string(), name: z.string() })
export const courseRunBaseSchema = z.object({
  id,
  template_id: id.nullish(),
  organisation_id: id.nullish(),
  created_at: instant,
  archived_at: instant.nullable(),
  published: z.boolean(),
  time_zone: z.string().nullable(),
  venue: z.string().nullable(),
  delivery_type: z.enum(['online', 'onsite']).nullable(),
  teaching_language: z.string().nullable(),
  creation_origin: z.string().nullish(),
  own_lecturers_only: z.boolean().optional(),
  organisations: z.object({ name: z.string() }).nullable(),
  course_sessions: z.array(
    z
      .object({ id, starts_at: instant, ends_at: instant })
      .refine((slot) => Date.parse(slot.starts_at) < Date.parse(slot.ends_at)),
  ),
  jobs: z.array(courseOrderSchema),
  topics: z.array(topic).optional(),
  readiness: courseCardReadinessBundleSchema.nullable().optional(),
})
const listSchema = z
  .array(courseRunBaseSchema.extend({ course_template_summary: courseTemplateContentSchema.nullable() }))
  .max(coursePageSize)
const detailSchema = z
  .array(courseRunBaseSchema.extend({ course_templates: courseTemplateContentSchema.nullable() }))
  .max(1)

export type CourseSummary = z.infer<typeof listSchema>[number]
export type CourseDetail = z.infer<typeof detailSchema>[number]
export type CourseOrder = z.infer<typeof courseOrderSchema>
export type CourseTopic = z.infer<typeof topic>
export type CourseSession = CourseDetail['course_sessions'][number]
export type CourseFailure = 'denied' | 'unavailable'
export type CourseCursor = Pick<CourseSummary, 'id' | 'created_at'>

export function courseRequest(
  actor: string,
  selection?: CourseCursor | string,
  assignments = false,
  includeReadiness?: boolean,
): Extract<CourseLibraryInput, { p_lookup: 'runs' }> {
  return {
    p_lookup: 'runs',
    actor,
    company: null,
    run: typeof selection === 'string' ? id.parse(selection) : null,
    before_at: typeof selection === 'object' ? selection.created_at : null,
    before_id: typeof selection === 'object' ? selection.id : null,
    metadata: true,
    assignments,
    own: false,
    internal: false,
    ...(includeReadiness !== undefined ? { include_readiness: includeReadiness } : {}),
  }
}

export function extractBundledReadiness(pageRows: readonly CourseSummary[]): {
  bundled: Map<string, CourseCardReadinessBundle>
  clearedIds: string[]
  missingIds: string[]
} {
  const bundled = new Map<string, CourseCardReadinessBundle>()
  const clearedIds: string[] = []
  const missingIds: string[] = []
  for (const row of pageRows) {
    if (row.archived_at) continue
    if ('readiness' in row && row.readiness !== undefined) {
      if (row.readiness === null) clearedIds.push(row.id)
      else bundled.set(row.id, row.readiness)
      continue
    }
    missingIds.push(row.id)
  }
  return { bundled, clearedIds, missingIds }
}

// PostgreSQL cursor values include fractions beyond JavaScript's millisecond precision.
function timestamp(value: string) {
  const subsecond = value.match(/\.(\d+)/)?.[1] ?? ''
  return BigInt(Date.parse(value)) * 1_000n + BigInt(subsecond.padEnd(6, '0').slice(3, 6))
}

export function coursePage(data: unknown, cursor?: CourseCursor) {
  const page = listSchema.parse(data)
  let previous = cursor
  const seen = new Set<string>()
  for (const row of page) {
    if (previous) {
      const newer = timestamp(row.created_at) - timestamp(previous.created_at)
      if (newer > 0n || (newer === 0n && row.id <= previous.id)) throw new Error('COURSE_CURSOR_INVALID')
    }
    if (seen.has(row.id)) throw new Error('COURSE_DUPLICATE')
    seen.add(row.id)
    previous = row
  }
  return page
}

export function courseDetail(data: unknown, requested: string) {
  const row = detailSchema.parse(data)[0]
  if (row && row.id !== requested) throw new Error('COURSE_DETAIL_MISMATCH')
  if (row && new Set(row.course_sessions.map((slot) => slot.id)).size !== row.course_sessions.length)
    throw new Error('COURSE_DUPLICATE_SESSION')
  return row
}

export function courseFailure(error: unknown): CourseFailure {
  const code = error && typeof error === 'object' && 'code' in error ? error.code : null
  return code === '42501' || code === 'PT403' || code === 'PT401' ? 'denied' : 'unavailable'
}

export function courseTitle(row: CourseDetail | CourseSummary) {
  const template = 'course_templates' in row ? row.course_templates : row.course_template_summary
  return template?.title?.trim() || row.jobs[0]?.title || 'Kurs ohne Titel'
}

export type CourseOfferBadge = { label: string; variant: 'success' | 'warning' | 'secondary' | 'outline' }
const offerBadges: Record<CourseOfferGroup, CourseOfferBadge> = {
  openOffer: { label: 'Offene Ausschreibung', variant: 'warning' },
  filledOffer: { label: 'Besetzt', variant: 'success' },
  draftOffer: { label: 'Entwurf', variant: 'secondary' },
  closedOffer: { label: 'Geschlossen', variant: 'outline' },
  noOffer: { label: 'Ohne Auftrag', variant: 'outline' },
  archivedRun: { label: 'Archiviert', variant: 'outline' },
}
/** The staffing state of a run as shown to people, derived from its linked jobs and claims. */
export function courseOfferBadge(row: CourseDetail | CourseSummary, now = Date.now()): CourseOfferBadge {
  return offerBadges[classifyCourseOffer(row, now)]
}

/** Names of lecturers with a confirmed assignment, in first-seen order and without duplicates. */
export function courseLecturers(row: CourseDetail | CourseSummary) {
  const names = new Set<string>()
  for (const job of row.jobs)
    for (const claim of job.job_claims ?? []) {
      const name = claim.profiles?.display_name.trim()
      if (name) names.add(name)
    }
  return [...names]
}

export type CoursePhase = 'upcoming' | 'running' | 'past' | 'unscheduled'
export const phaseFilters: Record<CoursePhase, string> = {
  upcoming: 'Bevorstehend',
  running: 'Laufend',
  past: 'Abgeschlossen',
  unscheduled: 'Ohne Termin',
}
export function coursePhase(row: Pick<CourseSummary, 'course_sessions'>, now = Date.now()): CoursePhase {
  const sessions = row.course_sessions
  if (!sessions.length) return 'unscheduled'
  if (sessions.every((slot) => Date.parse(slot.starts_at) > now)) return 'upcoming'
  return sessions.some((slot) => Date.parse(slot.ends_at) > now) ? 'running' : 'past'
}

export function courseStatus(row: CourseDetail | CourseSummary) {
  if (row.archived_at) return 'Archiviert'
  return row.published ? 'Veröffentlicht' : 'Entwurf'
}

/** Avoids duplicate or contradictory status badges (e.g. "Entwurf" beside "Besetzt" or "Offene Ausschreibung"). */
export function showCourseStatusBadge(row: CourseDetail | CourseSummary, offer: CourseOfferBadge) {
  if (row.archived_at) return false
  const status = courseStatus(row)
  if (status === offer.label) return false
  if (!row.published && (offer.label === 'Besetzt' || offer.label === 'Offene Ausschreibung')) return false
  return true
}

export function indexCourse(row: CourseSummary) {
  const title = courseTitle(row)
  const search = fold(
    [
      title,
      row.organisations?.name,
      row.venue,
      courseStatus(row),
      courseOfferBadge(row).label,
      ...courseLecturers(row),
      ...(row.topics ?? []).map((topic) => topic.name),
      row.delivery_type === 'online' ? 'Online' : row.delivery_type === 'onsite' ? 'Vor Ort' : '',
      ...row.jobs.map((job) => job.title),
    ].join(' '),
  )
  return { row, title, search, lecturers: courseLecturers(row) }
}
export type CourseEntry = ReturnType<typeof indexCourse>

export const offerFilters: Record<CourseOfferGroup, string> = {
  openOffer: 'Offene Ausschreibung',
  filledOffer: 'Besetzt',
  draftOffer: 'Auftragsentwurf',
  closedOffer: 'Geschlossen',
  noOffer: 'Ohne Auftrag',
  archivedRun: 'Archivierter Kurs',
}
export type CourseFacets = {
  lecturer?: string
  company?: string
  phase?: string
  /** Only courses the given user is confirmed to teach. */
  mine?: string
}
export function filterCourses(
  entries: CourseEntry[],
  term: string,
  status = 'all',
  offer = 'all',
  now = Date.now(),
  facets: CourseFacets = {},
) {
  const { lecturer = 'all', company = 'all', phase = 'all', mine } = facets
  if (
    !term.trim() &&
    status === 'all' &&
    offer === 'all' &&
    lecturer === 'all' &&
    company === 'all' &&
    phase === 'all' &&
    !mine
  )
    return entries
  const words = fold(term.trim()).split(/\s+/)
  return entries.filter((entry) => {
    const state = entry.row.archived_at ? 'archived' : entry.row.published ? 'published' : 'draft'
    return (
      (status === 'all' || status === state) &&
      (offer === 'all' || classifyCourseOffer(entry.row, now) === offer) &&
      (lecturer === 'all' || entry.lecturers.includes(lecturer)) &&
      (company === 'all' || entry.row.organisations?.name === company) &&
      (phase === 'all' || coursePhase(entry.row, now) === phase) &&
      (!mine || entry.row.jobs.some((job) => job.job_claims?.some((claim) => claim.lecturer_id === mine))) &&
      words.every((word) => entry.search.includes(word))
    )
  })
}

/** Sorted, unique values to offer as filter choices. */
export function courseFacetOptions(entries: CourseEntry[]) {
  const lecturers = new Set<string>()
  const companies = new Set<string>()
  for (const { row, lecturers: names } of entries) {
    names.forEach((name) => lecturers.add(name))
    if (row.organisations?.name) companies.add(row.organisations.name)
  }
  return {
    lecturers: [...lecturers].sort(deCollator.compare),
    companies: [...companies].sort(deCollator.compare),
  }
}

export type CourseLifecycleSection = 'draft' | 'open' | 'filled' | 'past'
export const lifecycleSections: { key: CourseLifecycleSection; label: string }[] = [
  { key: 'draft', label: 'Entwürfe' },
  { key: 'open', label: 'Offen & unbesetzt' },
  { key: 'filled', label: 'Besetzt & bevorstehend' },
  { key: 'past', label: 'Abgelaufen / Vergangen' },
]
export function courseEarliestStartMs(row: Pick<CourseSummary, 'course_sessions'>): number | null {
  if (!Array.isArray(row.course_sessions)) return null
  let min: number | null = null
  for (const slot of row.course_sessions) {
    const ms = Date.parse(slot.starts_at)
    if (Number.isFinite(ms) && (min === null || ms < min)) min = ms
  }
  return min
}
export function classifyCourseLifecycleSection(row: CourseSummary, now = Date.now()): CourseLifecycleSection {
  if (row.archived_at || coursePhase(row, now) === 'past') return 'past'
  const offer = classifyCourseOffer(row, now)
  if (!row.published && offer !== 'openOffer' && offer !== 'filledOffer') return 'draft'
  if (offer === 'filledOffer') return 'filled'
  return 'open'
}

export type CourseSortKey = 'date' | 'title' | 'company' | 'status'
export function sortCourses(entries: readonly CourseEntry[], sortBy: CourseSortKey): CourseEntry[] {
  return [...entries].sort((a, b) => {
    if (sortBy === 'date') {
      const aStart = courseEarliestStartMs(a.row)
      const bStart = courseEarliestStartMs(b.row)
      if (aStart !== null && bStart !== null && aStart !== bStart) return aStart - bStart
      if (aStart !== null && bStart === null) return -1
      if (aStart === null && bStart !== null) return 1
      return deCollator.compare(a.title ?? '', b.title ?? '') || a.row.id.localeCompare(b.row.id)
    }
    if (sortBy === 'title') return deCollator.compare(a.title ?? '', b.title ?? '')
    if (sortBy === 'company')
      return deCollator.compare(a.row.organisations?.name ?? '', b.row.organisations?.name ?? '')
    return deCollator.compare(courseStatus(a.row), courseStatus(b.row))
  })
}

export function courseTime(value: string, timeZone: string | null) {
  const zone = timeZone || 'UTC'
  let formatter: Intl.DateTimeFormat
  try {
    formatter = getDateTimeFormatter('de-DE', {
      timeZone: zone,
      dateStyle: 'medium',
      timeStyle: 'short',
    })
  } catch {
    return courseTime(value, 'UTC')
  }
  return formatter.format(new Date(value)) + (zone === 'UTC' ? ' UTC' : '')
}

export const priceAccess = z.object({ can_manage_gross: z.boolean() })
const report = z.array(
  z.object({
    job_id: id,
    claim_id: id.nullable(),
    currency: z.string().regex(/^[A-Z]{3}$/),
    gross_total_amount: z.number().nonnegative().nullable(),
  }),
)

export function orderPrices(data: unknown, job: string) {
  return report.parse(data).map((row) => {
    if (row.job_id !== job) throw new Error('COURSE_ORDER_MISMATCH')
    return {
      label: row.claim_id ? 'Bestätigter Auftrag' : 'Angebot',
      value:
        row.gross_total_amount === null
          ? 'Nicht hinterlegt'
          : formatCurrencyDe(row.gross_total_amount, row.currency),
    }
  })
}
export type PriceView = {
  job: string
  state: 'loading' | CourseFailure | 'ready'
  rows: ReturnType<typeof orderPrices>
}
