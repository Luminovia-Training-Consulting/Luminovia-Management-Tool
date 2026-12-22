import type { CourseLibraryInput, CourseLibraryRunsPage } from '../../shared/generated/rust'
import { classifyCourseOffer, type CourseOfferGroup } from '../../shared/courses/course-offer-status'
import { z } from 'zod'

export type { CourseLibraryInput, CourseLibraryRunsPage }
export const coursePageSize = 50
const id = z.uuid()
const instant = z.iso.datetime({ offset: true })
const content = z.object({
  title: z.string().nullable(),
  description: z.string().nullable(),
  syllabus: z.string().nullable().optional(),
  prerequisites: z.string().nullable().optional(),
  exam_required: z.boolean(),
})
const order = z.object({
  id,
  title: z.string(),
  status: z.string(),
  company_internal: z.boolean(),
  capacity: z.number().int().positive().optional(),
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
const run = z.object({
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
  jobs: z.array(order),
})
const listSchema = z.array(run.extend({ course_template_summary: content.nullable() })).max(coursePageSize)
const detailSchema = z.array(run.extend({ course_templates: content.nullable() })).max(1)

export type CourseSummary = z.infer<typeof listSchema>[number]
export type CourseDetail = z.infer<typeof detailSchema>[number]
export type CourseOrder = z.infer<typeof order>
export type CourseSession = CourseDetail['course_sessions'][number]
export type CourseFailure = 'denied' | 'unavailable'
export type CourseCursor = Pick<CourseSummary, 'id' | 'created_at'>

export function courseRequest(
  actor: string,
  selection?: CourseCursor | string,
  assignments = false,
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
  }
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

export function courseStatus(row: CourseDetail | CourseSummary) {
  if (row.archived_at) return 'Archiviert'
  return row.published ? 'Veröffentlicht' : 'Entwurf'
}

function fold(value: string) {
  return value.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replaceAll('ß', 'ss')
}

export function indexCourse(row: CourseSummary) {
  const title = courseTitle(row)
  const search = fold(
    [
      title,
      row.organisations?.name,
      row.venue,
      courseStatus(row),
      row.delivery_type === 'online' ? 'Online' : row.delivery_type === 'onsite' ? 'Vor Ort' : '',
      ...row.jobs.map((job) => job.title),
    ].join(' '),
  )
  return { row, title, search }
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
export function filterCourses(
  entries: CourseEntry[],
  term: string,
  status = 'all',
  offer = 'all',
  now = Date.now(),
) {
  if (!term.trim() && status === 'all' && offer === 'all') return entries
  const words = fold(term.trim()).split(/\s+/)
  return entries.filter((entry) => {
    const state = entry.row.archived_at ? 'archived' : entry.row.published ? 'published' : 'draft'
    return (
      (status === 'all' || status === state) &&
      (offer === 'all' || classifyCourseOffer(entry.row, now) === offer) &&
      words.every((word) => entry.search.includes(word))
    )
  })
}

const dates = new Map<string, Intl.DateTimeFormat>()
export function courseTime(value: string, timeZone: string | null) {
  const zone = timeZone || 'UTC'
  let formatter = dates.get(zone)
  if (!formatter) {
    try {
      formatter = new Intl.DateTimeFormat('de-DE', {
        timeZone: zone,
        dateStyle: 'medium',
        timeStyle: 'short',
      })
    } catch {
      return courseTime(value, 'UTC')
    }
    dates.set(zone, formatter)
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
          : new Intl.NumberFormat('de-DE', { style: 'currency', currency: row.currency }).format(
              row.gross_total_amount,
            ),
    }
  })
}
export type PriceView = {
  job: string
  state: 'loading' | CourseFailure | 'ready'
  rows: ReturnType<typeof orderPrices>
}
