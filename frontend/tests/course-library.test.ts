import { describe, expect, it } from 'vitest'
import {
  courseDetail,
  courseFailure,
  coursePage,
  courseRequest,
  courseTime,
  courseTitle,
  filterCourses,
  indexCourse,
  orderPrices,
  priceAccess,
} from '../app/lib/course-library'

const actor = 'be672220-50b6-404b-9710-df92d2e8c95c'
const id = '045360e7-cb22-42d2-8d55-11fc4d8745f3'
const job = 'f7d15bd2-d907-4300-8037-94d12cc9e315'
const run = {
  id,
  created_at: '2026-03-04T10:00:00.123456+00:00',
  archived_at: null,
  published: false,
  time_zone: 'Europe/Berlin',
  delivery_type: 'onsite',
  venue: 'Hauptstraße',
  teaching_language: 'de',
  organisations: { name: 'Köln GmbH' },
  course_sessions: [{ id, starts_at: '2026-03-29T00:30:00+00:00', ends_at: '2026-03-29T01:30:00+00:00' }],
  jobs: [{ id: job, title: 'Einführung SQL', status: 'draft', company_internal: false }],
}
const summary = { title: 'Datenbanken', description: null, exam_required: false }
const row = { ...run, course_template_summary: summary }

describe('Kursbibliothek', () => {
  it('separates publication and staffing and respects the first slot and claim deadline locally', () => {
    const entry = (order: unknown) =>
      coursePage([{ ...row, published: false, jobs: [order] }]).map(indexCourse)
    const offer = {
      ...row.jobs[0],
      status: 'published',
      first_session: [{ starts_at: '2027-01-19T13:00:00Z' }],
      claim_deadline: '2027-01-16T13:00:00Z',
    }
    const before = Date.parse('2027-01-15T00:00Z')
    expect(filterCourses(entry(offer), 'Koln', 'draft', 'openOffer', before)).toHaveLength(1)
    expect(filterCourses(entry(offer), '', 'published', 'openOffer', before)).toHaveLength(0)
    expect(
      filterCourses(entry(offer), '', 'all', 'closedOffer', Date.parse(offer.claim_deadline)),
    ).toHaveLength(1)
    expect(
      filterCourses(entry({ ...offer, first_session: [] }), '', 'all', 'openOffer', before),
    ).toHaveLength(0)
    expect(
      filterCourses(entry({ ...offer, status: 'filled' }), '', 'all', 'filledOffer', before),
    ).toHaveLength(1)
  })
  it('uses the exact Rust selector and keeps detail requests separate from cursors', () => {
    expect(courseRequest(actor, run)).toEqual({
      actor,
      company: null,
      run: null,
      p_lookup: 'runs',
      assignments: false,
      own: false,
      metadata: true,
      internal: false,
      before_at: run.created_at,
      before_id: run.id,
    })
    expect(courseRequest(actor, id, true)).toEqual({
      actor,
      company: null,
      p_lookup: 'runs',
      assignments: true,
      own: false,
      metadata: true,
      internal: false,
      run: id,
      before_at: null,
      before_id: null,
    })
    expect(() => courseRequest(actor, 'kein-kurs')).toThrow()
  })

  it('preserves microsecond ordering and rejects oversized, duplicate or reversed pages', () => {
    const earlier = { ...row, created_at: '2026-03-04T10:00:00.123455+00:00' }
    expect(coursePage([earlier], { ...run, id: job })).toHaveLength(1)
    expect(() => coursePage([row], { ...earlier, id: actor })).toThrow()
    expect(() => coursePage([row, row])).toThrow()
    expect(() => coursePage([row, { ...row, id: job }, earlier])).toThrow()
    expect(() => coursePage(Array(51).fill(row))).toThrow()
    expect(() => coursePage(null)).toThrow()
  })

  it('accepts restricted metadata, validates the requested ID and preserves full course content', () => {
    expect(courseDetail([], id)).toBeUndefined()
    const detail = { ...run, course_templates: { ...summary, syllabus: 'Joins' } }
    expect(courseDetail([detail], id)?.course_templates?.syllabus).toBe('Joins')
    expect(() => courseDetail([detail], actor)).toThrow()
    expect(() => courseDetail([row], id)).toThrow()
    expect(courseTitle({ ...row, course_template_summary: null })).toBe('Einführung SQL')
  })

  it('searches normalized titles, places and jobs without requiring another request', () => {
    const entries = coursePage([row]).map(indexCourse)
    expect(filterCourses(entries, 'koln  STRASSE Daten SQL')).toEqual(entries)
    expect(filterCourses(entries, '  ')).toBe(entries)
    expect(filterCourses(entries, 'Berlin')).toEqual([])
  })

  it('renders times in the course timezone across the spring clock change', () => {
    expect(courseTime(run.course_sessions[0]!.starts_at, run.time_zone)).toContain('01:30')
    expect(courseTime(run.course_sessions[0]!.ends_at, run.time_zone)).toContain('03:30')
    expect(courseTime(run.course_sessions[0]!.ends_at, 'unknown')).toContain('UTC')
  })

  it('keeps the confirmed allocation and separates active runs from archived publications', () => {
    const detail = {
      ...run,
      creation_origin: 'company',
      own_lecturers_only: true,
      course_templates: summary,
      jobs: [
        {
          ...run.jobs[0],
          capacity: 2,
          job_claims: [{ status: 'confirmed', lecturer_id: actor, profiles: { display_name: 'Beispiel' } }],
        },
      ],
    }
    expect(courseDetail([detail], id)).toMatchObject(detail)
    expect(() =>
      courseDetail([{ ...detail, course_sessions: [...run.course_sessions, ...run.course_sessions] }], id),
    ).toThrow('COURSE_DUPLICATE_SESSION')
    const archived = indexCourse({ ...coursePage([row])[0]!, published: true, archived_at: row.created_at })
    const draft = indexCourse(coursePage([row])[0]!)
    expect(filterCourses([archived, draft], '', 'draft')).toEqual([draft])
    expect(filterCourses([archived, draft], '', 'published')).toEqual([])
    expect(filterCourses([archived, draft], 'sql', 'archived')).toEqual([archived])
  })

  it('rejects mismatched prices and never converts restricted totals to zero', () => {
    const price = { job_id: job, claim_id: null, gross_total_amount: null, currency: 'EUR' }
    expect(orderPrices([price], job)[0]?.value).toBe('Nicht hinterlegt')
    expect(orderPrices([{ ...price, gross_total_amount: 250.25 }], job)[0]?.value).toContain('250,25')
    expect(() => orderPrices([price], id)).toThrow()
    expect(priceAccess.safeParse({ can_manage_gross: 'true' }).success).toBe(false)
    expect(courseFailure({ code: '42501' })).toBe('denied')
    expect(courseFailure({ code: '503' })).toBe('unavailable')
  })
})
