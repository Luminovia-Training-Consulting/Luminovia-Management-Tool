import { afterEach, describe, it, expect, vi } from 'vitest'
import { defaultDashboardPreferences, teachingDaySchema } from '../shared/settings/personal-schema'
import { clearPortalQueries } from '../app/lib/query-client'
import {
  assignmentPreview,
  changePreparation,
  dashboardScope,
  displayedPanels,
  missingFees,
  readFees,
  readFinancialSummary,
  readDashboard,
  readScope,
  readNextStep,
  upcomingOverviewCourses,
} from '../app/lib/dashboard'
import type { CourseSummary } from '../app/lib/course-library'
import type { ScopedRpc } from '../app/lib/scoped-rpc'
afterEach(() => {
  clearPortalQueries()
})
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const job = '1dfa270d-07b9-4bdb-92d8-68d940d7272b'
const other = '90990f89-1b9a-4410-9822-3071f801e396'
const at = '2027-01-18T07:00:00.000Z'
const dates = {
  id: actor,
  starts_at: at,
  ends_at: '2027-01-18T17:00:00.000Z',
  job: { id: job, title: 'VM' },
  accepted_fee: { total_amount: 2150, currency: 'EUR' },
}
const data = {
  open_count: 301,
  assignment_count: 24,
  next_session_count: 86,
  matching: false,
  suggestions: [],
  next_assignments: [dates],
  management: { drafts: 7, expired: 2, upcoming: 5 },
  as_of: at,
}
const teaching = dashboardScope(['lecturer'], false)
describe('dashboard projections', () => {
  it('retrieves an exact actor scope and respects mixed roles', async () => {
    const read = vi.fn().mockResolvedValue(['client', 'management', 'senior_lecturer'])
    const scope = await readScope(read, actor, true)
    expect(read).toHaveBeenCalledWith('session_directory', { p_lookup: 'roles', user: actor })
    expect(scope).toMatchObject({ client: true, company: false, teaching: true, manage: true })
    expect(
      displayedPanels(scope, {
        ...defaultDashboardPreferences,
        widget_order: ['followups', 'activity', 'contracts', 'files', 'teaching_day'],
      }),
    ).toEqual(['followups', 'teaching_day'])
    expect(
      displayedPanels(scope, { ...defaultDashboardPreferences, hidden_widgets: ['teaching_day'] }),
    ).toEqual(['followups'])
    expect(displayedPanels(dashboardScope(['admin'], false), defaultDashboardPreferences)).toEqual([])
  })
  it('keeps projected counts and hides management or fees by scope', async () => {
    const rpc = vi.fn().mockResolvedValue(data)
    const teacher = await readDashboard(rpc, teaching)
    expect(teacher).toMatchObject({
      management: null,
      open_count: 301,
      assignment_count: 24,
      next_session_count: 86,
    })
    expect(assignmentPreview(teacher)[0]?.fee?.total_amount).toBe(2150)
    expect(missingFees(teacher)).toEqual([])
    const client = await readDashboard(rpc, dashboardScope(['client'], false))
    expect(assignmentPreview(client)[0]?.fee).toBeNull()
    expect(client.management?.expired).toBe(2)
    await expect(readDashboard(rpc, dashboardScope([], true))).rejects.toThrow('denied')
    expect(rpc).toHaveBeenCalledTimes(2)
  })
  it('requests missing legacy fees once and never overrides explicit null', async () => {
    const rows = [
      { ...dates, accepted_fee: null },
      { ...dates, id: other, accepted_fee: undefined },
    ]
    const result = await readDashboard(
      (async () => ({ ...data, next_assignments: rows })) as unknown as ScopedRpc,
      teaching,
    )
    const ids = missingFees(result)
    expect(ids).toEqual([job])
    const read = vi.fn().mockResolvedValue([{ job_id: job, currency: 'EUR', total_amount: 0 }])
    const fees = await readFees(read, actor, ids)
    expect(read).toHaveBeenCalledWith('my_assignment_fees', { p_actor: actor, p_job_ids: [job] })
    expect(assignmentPreview(result, fees).map((s) => s.fee?.total_amount)).toEqual([undefined, 0])
    await expect(readFees(read, actor, [other])).rejects.toThrow('fee_scope')
    expect((await readFees(read, actor, [])).size).toBe(0)
    expect(read).toHaveBeenCalledTimes(2)
  })
  it('rejects unexpected receipt shapes and preparation codes', async () => {
    await expect(
      readDashboard((async () => ({ ...data, open_count: -1 })) as unknown as ScopedRpc, teaching),
    ).rejects.toThrow()
    await expect(
      readNextStep(
        (async () => ({
          id: actor,
          step: { code: 'unknown', responsible: 'lecturer' },
        })) as unknown as ScopedRpc,
        job,
      ),
    ).rejects.toThrow()
  })
  it('commits only acknowledged versions and updates all sessions for that claim', async () => {
    const prep = { materials_ready: false, location_ready: false, contact_ready: false, version: 2 }
    const item = {
      ...dates,
      job_id: job,
      claim_id: actor,
      title: 'Kurs',
      customer_name: 'Test',
      location: '',
      documents: [],
      delivery_type: 'online',
      time_zone: 'Europe/Berlin',
      preparation: prep,
    }
    const day = teachingDaySchema.parse({
      day: '2027-01-18',
      time_zone: 'Europe/Berlin',
      sessions: [item, { ...item, id: other }],
    })
    const read = vi.fn().mockResolvedValue({ ...prep, materials_ready: true, version: 3 })
    const result = await changePreparation(read, day, day.sessions[0]!, 'materials_ready', true)
    expect(read).toHaveBeenCalledWith('save_teaching_preparation', {
      p_claim_id: actor,
      p_item: 'materials_ready',
      p_done: true,
      p_expected_version: 2,
    })
    expect(result.sessions.every((s) => s.preparation.materials_ready)).toBe(true)
    expect(day.sessions[0]?.preparation.materials_ready).toBe(false)
    await expect(changePreparation(read, result, day.sessions[0]!, 'materials_ready', true)).rejects.toThrow(
      'denied',
    )
    await expect(
      changePreparation(
        (async () => prep) as unknown as ScopedRpc,
        day,
        day.sessions[0]!,
        'contact_ready',
        true,
      ),
    ).rejects.toThrow('stale_preparation')
  })
  it('caches actor-scoped dashboard reads via SWR without leaking across actors', async () => {
    const readDash = vi.fn().mockResolvedValue(data)
    expect(await readDashboard(readDash, teaching, actor)).toMatchObject({ open_count: 301 })
    expect(await readDashboard(readDash, teaching, actor)).toMatchObject({ open_count: 301 })
    expect(readDash).toHaveBeenCalledTimes(1)
    expect(await readDashboard(readDash, teaching, other)).toMatchObject({ open_count: 301 })
    expect(readDash).toHaveBeenCalledTimes(2)

    const readSummary = vi.fn().mockResolvedValue([
      {
        kind: 'lecturer',
        currency: 'EUR',
        amount: 420,
        accepted_gross: null,
        organisation_id: null,
        organisation_name: null,
      },
    ])
    expect(await readFinancialSummary(readSummary, actor)).toHaveLength(1)
    expect(await readFinancialSummary(readSummary, actor)).toHaveLength(1)
    expect(readSummary).toHaveBeenCalledTimes(1)
  })
  it('projects active, upcoming, and unscheduled non-archived courses sorted by urgency', () => {
    const now = Date.parse('2027-01-18T10:00:00.000Z')
    const makeCourse = (id: string, overrides: Partial<CourseSummary>): CourseSummary => ({
      id,
      template_id: null,
      organisation_id: null,
      created_at: '2027-01-01T08:00:00.000Z',
      archived_at: null,
      published: true,
      time_zone: 'Europe/Berlin',
      venue: null,
      delivery_type: 'online',
      teaching_language: 'de',
      organisations: { name: 'Acme GmbH' },
      course_sessions: [],
      jobs: [],
      course_template_summary: {
        title: `Kurs ${id}`,
        description: null,
        exam_required: false,
      },
      ...overrides,
    })
    const rows: CourseSummary[] = [
      makeCourse('archived', {
        archived_at: '2027-01-10T08:00:00.000Z',
        course_sessions: [
          { id: 's-arch', starts_at: '2027-01-20T09:00:00.000Z', ends_at: '2027-01-20T12:00:00.000Z' },
        ],
      }),
      makeCourse('past', {
        course_sessions: [
          { id: 's-past', starts_at: '2027-01-10T09:00:00.000Z', ends_at: '2027-01-10T12:00:00.000Z' },
        ],
      }),
      makeCourse('upcoming-later', {
        course_sessions: [
          { id: 's-u2', starts_at: '2027-01-25T09:00:00.000Z', ends_at: '2027-01-25T12:00:00.000Z' },
        ],
      }),
      makeCourse('unscheduled', { course_sessions: [] }),
      makeCourse('running', {
        course_sessions: [
          { id: 's-r0', starts_at: '2027-01-17T09:00:00.000Z', ends_at: '2027-01-17T12:00:00.000Z' },
          { id: 's-r1', starts_at: '2027-01-18T09:00:00.000Z', ends_at: '2027-01-18T12:00:00.000Z' },
        ],
      }),
      makeCourse('upcoming-soon', {
        course_sessions: [
          { id: 's-u1', starts_at: '2027-01-19T09:00:00.000Z', ends_at: '2027-01-19T12:00:00.000Z' },
        ],
      }),
    ]
    const result = upcomingOverviewCourses(rows, now, 3)
    expect(result.map((c) => [c.id, c.phase, c.nextSessionAt])).toEqual([
      ['running', 'running', '2027-01-18T09:00:00.000Z'],
      ['upcoming-soon', 'upcoming', '2027-01-19T09:00:00.000Z'],
      ['upcoming-later', 'upcoming', '2027-01-25T09:00:00.000Z'],
    ])
    const allActive = upcomingOverviewCourses(rows, now, 6)
    expect(allActive.map((c) => c.id)).toEqual(['running', 'upcoming-soon', 'upcoming-later', 'unscheduled'])
    expect(allActive.at(-1)).toMatchObject({ phase: 'unscheduled', nextSessionAt: null })
  })
  it('invalidates sr:dashboard:* keys without trailing colons', async () => {
    const { invalidateDashboardCache } = await import('../app/lib/dashboard')
    const { peekPortalQuery, portalQueryKey, setPortalQueryData } = await import('../app/lib/query-client')
    const targets = [
      ['summary', 'sr:dashboard:summary', 'row-1'],
      ['fees', 'sr:dashboard:fees', 'row-2'],
      ['next', 'sr:dashboard:next', 'row-3'],
      ['teaching-day', 'sr:dashboard:teaching-day', 'day'],
    ] as const
    for (const [target, srKey, key] of targets) {
      const qk = portalQueryKey(actor, 'jobs.read', srKey, key)
      setPortalQueryData(qk, { ok: target })
      expect(peekPortalQuery(qk)).toEqual({ ok: target })
      invalidateDashboardCache(actor, target)
      expect(peekPortalQuery(qk)).toBeUndefined()
    }
  })
})
