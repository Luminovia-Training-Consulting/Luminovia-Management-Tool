// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import LearningAssessmentCharts from '../app/components/organisms/LearningAssessmentCharts.vue'
import ProfileOutlookCard from '../app/components/templates/ProfileOutlookCard.vue'
import { csvCell } from '../app/lib/csv-export'
import { barRects, donutSlices, linePoints } from '../app/lib/finance-charts'
import {
  assertPersonalAnalyticsReport,
  buildAssessmentPercentBarWidth,
  buildLearningAnalyticsCsv,
  buildLearningAnalyticsJson,
  buildLearningAssessmentRows,
  buildLearningAttendanceDonut,
  buildLearningCourseTrendSeries,
  buildLearningParticipationSeries,
  learningAnalyticsPreset,
  learningPeriodUntil,
  learningRate,
  learningRateLabel,
  learningReportPages,
  learningScopeOptions,
  summarizeProfileOutlook,
  type AnalyticsReport,
  type LearningAnalyticsReport,
} from '../app/lib/learning-analytics'
import type { RequestContext } from '../app/lib/scoped-rpc'
import routerOptions from '../app/router.options'

const scopedRpcMock = vi.fn()

vi.mock('~/lib/scoped-rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../app/lib/scoped-rpc')>()
  return {
    ...actual,
    scopedRpc: (...args: unknown[]) => scopedRpcMock(...args),
  }
})

vi.mock('~/composables/useLocale', () => ({
  useLocale: () => ({
    locale: ref<'de' | 'en'>('de'),
    isEnglish: ref(false),
    word: (de: string, _en: string) => de,
  }),
}))

const courseA = '11111111-1111-4111-8111-111111111111'
const courseB = '22222222-2222-4222-8222-222222222222'

const sampleReport: LearningAnalyticsReport = {
  time_zone: 'Europe/Berlin',
  assessment: {
    metric_version: 1,
    minimum_learner_count: 3,
    courses: [
      {
        course_id: courseA,
        quiz_learners: 6,
        quiz_attempts: 11,
        quiz_passes: 5,
        quiz_best_average: 84.5,
        published_grades: 4,
        published_grade_average: 78.25,
        submission_learners: 5,
        submission_attempts: 7,
        released_reviews: 4,
        competency_learners: null,
        competency_decisions: null,
      },
    ],
  },
  totals: {
    courses: 30,
    upcoming: 5,
    participants: 18,
    enrolments: 20,
    completions: 15,
    certificates: 10,
    sessions: 12,
    minutes: 540,
    present: 18,
    absent: 2,
    excused: 3,
  },
  months: [
    { month: '2026-10-01', finished: 2, upcoming: 0, enrolments: 8, completions: 7 },
    { month: '2026-11-01', finished: 1, upcoming: 3, enrolments: 12, completions: 8 },
  ],
  courses: [
    {
      id: courseA,
      title: '=HYPERLINK("https://evil.example","Alpha")',
      organisation: 'Luminovia GmbH',
      class_name: 'Cohort; "A"',
      status: 'running',
      starts_at: '2026-10-15T08:00:00Z',
      ends_at: '2026-11-15T16:00:00Z',
      cohort_date: '2026-10-15',
      enrolments: 12,
      completions: 9,
      certificates: 6,
      sessions: 8,
      minutes: 360,
      present: 12,
      absent: 1,
      excused: 2,
    },
    {
      id: courseB,
      title: 'Archived Workshop',
      organisation: 'Luminovia GmbH',
      class_name: null,
      status: 'archived',
      starts_at: null,
      ends_at: null,
      cohort_date: '2026-11-01',
      enrolments: 8,
      completions: 6,
      certificates: 4,
      sessions: 4,
      minutes: 180,
      present: 6,
      absent: 1,
      excused: 1,
    },
  ],
}

const emptyMoney = {
  past_net: null,
  future_net: null,
  past_gross: null,
  future_gross: null,
  missing_gross: null,
  known_platform_margin: null,
  lecturer_cash: null,
  customer_cash: null,
}

const samplePersonalReport: AnalyticsReport = {
  time_zone: 'Europe/Berlin',
  can_model_pipeline: false,
  months: [
    {
      month: '2026-12-01',
      history: true,
      forecast: true,
      past_assignments: 1,
      future_assignments: 2,
      past_minutes: 60,
      future_minutes: 180,
      open_positions: null,
      currencies: {
        EUR: { ...emptyMoney, future_net: 120.1 },
        AUD: { ...emptyMoney, future_net: 0 },
        USD: { ...emptyMoney, future_net: 50.25 },
      },
    },
    {
      month: '2027-01-01',
      history: false,
      forecast: true,
      past_assignments: 0,
      future_assignments: 3,
      past_minutes: 0,
      future_minutes: 240,
      open_positions: null,
      currencies: {
        EUR: { ...emptyMoney, future_net: 80.2 },
        AUD: { ...emptyMoney },
        USD: { ...emptyMoney, future_net: 49.75 },
      },
    },
  ],
}

function makeContext(userId = 'lecturer-1'): RequestContext {
  return {
    client: {} as SupabaseClient,
    session: { user: { id: userId } } as unknown as Session,
    signal: new AbortController().signal,
    permissions: [],
  }
}

describe('learning analytics period presets and bounds (date-fns)', () => {
  it('computes around, historyYear, and nextQuarter in UTC and across zones', () => {
    expect(learningAnalyticsPreset('around', '2026-12-25', 'UTC')).toEqual({
      from: '2026-07-01',
      through: '2027-06-30',
    })
    expect(learningAnalyticsPreset('historyYear', '2026-12-25', 'UTC')).toEqual({
      from: '2026-01-01',
      through: '2026-12-25',
    })
    expect(learningAnalyticsPreset('nextQuarter', '2026-12-25', 'UTC')).toEqual({
      from: '2026-12-25',
      through: '2027-03-24',
    })
    // Leap year month end
    expect(learningAnalyticsPreset('nextQuarter', '2024-01-01', 'UTC')).toEqual({
      from: '2024-01-01',
      through: '2024-03-30',
    })
    // Instant near UTC midnight shifts forward in Australia/Sydney
    expect(
      learningAnalyticsPreset('nextQuarter', new Date('2026-12-25T23:30:00Z'), 'Australia/Sydney').from,
    ).toBe('2026-12-26')
    // Invalid date returns empty bounds
    expect(learningAnalyticsPreset('nextQuarter', 'not-a-date', 'UTC')).toEqual({ from: '', through: '' })
  })

  it('validates custom periods and computes exclusive p_until within 731 days', () => {
    expect(learningPeriodUntil({ from: '2026-01-01', through: '2026-01-31' })).toBe('2026-02-01')
    expect(learningPeriodUntil({ from: '2026-01-01', through: '2027-12-31' })).toBe('2028-01-01')
    // 731+ inclusive days rejected (leap year 2024 has 366 days + 365 = 731 days => diff 730 allowed, 731 rejected)
    expect(learningPeriodUntil({ from: '2024-01-01', through: '2025-12-31' })).toBe('2026-01-01')
    expect(learningPeriodUntil({ from: '2024-01-01', through: '2026-01-01' })).toBeNull()
    expect(learningPeriodUntil({ from: '2026-05-02', through: '2026-05-01' })).toBeNull()
    expect(learningPeriodUntil({ from: '2026-02-30', through: '2026-03-01' })).toBeNull()
  })

  it('computes pagination, scope options, and rates', () => {
    expect(learningReportPages(0)).toBe(1)
    expect(learningReportPages(25)).toBe(1)
    expect(learningReportPages(26)).toBe(2)
    expect(learningRate(15, 20)).toBe(75)
    expect(learningRate(0, 0)).toBeNull()
    expect(learningRateLabel(18, 20, 'de-DE')).toContain('90')
    expect(learningRateLabel(1, 0, 'de-DE')).toBe('—')
    expect(
      learningScopeOptions({
        personal: true,
        staff: true,
        time_zone: 'UTC',
        organisations: [{ id: courseA, name: 'Org', company: true }],
      }),
    ).toMatchObject({ scopes: ['staff', 'company', 'personal'], defaultScope: 'staff' })
  })
})

describe('CSV escaping and JSON export builders', () => {
  it('neutralizes formula prefixes and matches csv-export.ts semicolon quoting', () => {
    expect(csvCell('=SUM(A1)')).toBe("'=SUM(A1)")
    expect(csvCell('+cmd')).toBe("'+cmd")
    expect(csvCell('-10')).toBe("'-10")
    expect(csvCell('@foo')).toBe("'@foo")
    expect(csvCell('\tbar')).toBe("'\tbar")
    expect(csvCell('\rbaz')).toBe('"\'\rbaz"')
    expect(csvCell('Cohort; "A"')).toBe('"Cohort; ""A"""')

    const { filename, headers, csv } = buildLearningAnalyticsCsv(
      sampleReport,
      { from: '2026-10-01', through: '2026-11-30' },
      1,
    )
    expect(filename).toBe('luminovia-learning-analytics-2026-10-01-2026-11-30-p1.csv')
    expect(csv.startsWith('\uFEFF')).toBe(true)
    expect(csv).toContain('\r\n')
    expect(headers).toContain('metric_version')
    expect(headers).toContain('minimum_learner_count')
    expect(csv).toContain('\'=HYPERLINK(""https://evil.example"",""Alpha"")')
    expect(csv).toContain('"Cohort; ""A"""')
  })

  it('builds structured JSON export payloads preserving thresholded assessment metadata', () => {
    const { filename, payload } = buildLearningAnalyticsJson(
      sampleReport,
      { from: '2026-10-01', through: '2026-11-30' },
      2,
      'staff',
      null,
    )
    expect(filename).toBe('luminovia-learning-analytics-2026-10-01-2026-11-30-p2.json')
    expect(payload.schema_version).toBe('luminovia.learning-analytics/1')
    expect(payload.page).toBe(2)
    expect(payload.report.assessment?.metric_version).toBe(1)
    expect(payload.report.assessment?.minimum_learner_count).toBe(3)
    expect(payload.report.assessment?.courses[0]?.competency_learners).toBeNull()
  })
})

describe('SVG chart data scaling helpers', () => {
  it('scales trend, participation, donut, and assessment percentage bars', () => {
    const trend = buildLearningCourseTrendSeries(sampleReport.months, {
      finished: 'Beendet',
      upcoming: 'Bevorstehend',
    })
    expect(trend.hasData).toBe(true)
    const rects = barRects(trend.series, 2, 3)
    expect(rects.length).toBe(3)
    expect(rects.every((r) => r.width > 0 && r.height > 0)).toBe(true)

    const part = buildLearningParticipationSeries(sampleReport.months, {
      enrolments: 'Teilnahmen',
      completions: 'Abschlüsse',
    })
    const pts = linePoints(part[0]!.values, 12)
    expect(pts[1]?.y).toBe(0)

    const donut = buildLearningAttendanceDonut(sampleReport.totals, {
      present: 'Anwesend',
      absent: 'Abwesend',
    })
    expect(donut.total).toBe(20)
    expect(donut.presentRate).toBe(90)
    expect(donut.excused).toBe(3)
    expect(donutSlices(donut.entries).map((s) => s.dash)).toEqual([90, 10])

    expect(buildAssessmentPercentBarWidth(null)).toBe(0)
    expect(buildAssessmentPercentBarWidth(-5)).toBe(0)
    expect(buildAssessmentPercentBarWidth(50)).toBe(24)
    expect(buildAssessmentPercentBarWidth(120)).toBe(48)
    expect(buildLearningAssessmentRows(sampleReport)).toHaveLength(1)
  })
})

describe('LearningAssessmentCharts rendering', () => {
  it('renders KPIs, UTable breakdown, assessment thresholds with SVG bars, charts, pagination, and exports', async () => {
    const wrapper = mount(LearningAssessmentCharts, {
      props: {
        report: sampleReport,
        scope: 'staff',
        page: 1,
        locale: 'de',
      },
      global: {
        stubs: {
          NuxtLink: {
            props: ['to'],
            template: '<a :href="typeof to === \'string\' ? to : to.path"><slot /></a>',
          },
        },
      },
    })
    await flushPromises()

    expect(wrapper.text()).toContain('30')
    expect(wrapper.text()).toContain('18')
    expect(wrapper.text()).toContain('Kennzahlen-Version 1')
    expect(wrapper.text()).toContain('mindestens 3 beitragende Teilnehmende')
    expect(wrapper.text()).toContain('v1 · n ≥ 3')
    expect(wrapper.text()).toContain('Archived Workshop')
    expect(wrapper.text()).toContain('Seite 1 von 2')
    expect(wrapper.text()).toContain('Entschuldigt: 3')
    expect(wrapper.findAll('svg rect.fill-primary').length).toBeGreaterThan(0)
    expect(wrapper.findAll('svg rect.fill-success').length).toBeGreaterThan(0)
    expect(wrapper.findAll('svg path.stroke-primary').length).toBeGreaterThan(0)
    expect(wrapper.findAll('svg circle.stroke-primary').length).toBeGreaterThan(0)
    expect(wrapper.html()).not.toContain('style=')

    const buttons = wrapper.findAll('button')
    await buttons.find((b) => b.text() === 'CSV')!.trigger('click')
    await buttons.find((b) => b.text() === 'JSON')!.trigger('click')
    await buttons.find((b) => b.text().includes('Nächste Seite'))!.trigger('click')
    expect(wrapper.emitted('exportCsv')).toHaveLength(1)
    expect(wrapper.emitted('exportJson')).toHaveLength(1)
    expect(wrapper.emitted('update:page')).toEqual([[2]])

    await buttons.find((b) => b.text().includes('Tabelle'))!.trigger('click')
    expect(wrapper.text()).toContain('Diagramm')
    wrapper.unmount()
  })

  it('shows empty state when report has zero courses', () => {
    const wrapper = mount(LearningAssessmentCharts, {
      props: {
        report: {
          ...sampleReport,
          totals: { ...sampleReport.totals, courses: 0 },
          courses: [],
          assessment: undefined,
        },
        scope: 'personal',
        page: 1,
        locale: 'de',
      },
      global: { stubs: { NuxtLink: { template: '<a><slot /></a>' } } },
    })
    expect(wrapper.text()).toContain('Für diese Auswahl wurden keine Kurse gefunden.')
    wrapper.unmount()
  })
})

describe('ProfileOutlook aggregation and rendering', () => {
  beforeEach(() => {
    scopedRpcMock.mockReset()
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-25T10:00:00Z'))
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('aggregates personal future hours, starts, and cent-exact fees per currency', () => {
    const summary = summarizeProfileOutlook(samplePersonalReport, 'de-DE', 'Geplante Stunden')
    expect(summary.starts).toBe(5)
    expect(summary.minutes).toBe(420)
    expect(summary.hours).toBe(7)
    expect(summary.hasDuration).toBe(true)
    expect(summary.fees.map((f) => [f.currency, f.cents])).toEqual([
      ['EUR', 20030],
      ['USD', 10000],
    ])
    expect(summary.series[0]?.values).toEqual([3, 4])

    expect(() => assertPersonalAnalyticsReport(samplePersonalReport)).not.toThrow()
    expect(() =>
      assertPersonalAnalyticsReport({
        ...samplePersonalReport,
        months: [{ ...samplePersonalReport.months[0]!, open_positions: 2 }],
      }),
    ).toThrow('analytics_scope')
  })

  it('calls personal analytics_report with 90-day nextQuarter range and renders chart + link', async () => {
    scopedRpcMock.mockResolvedValue(samplePersonalReport)
    const wrapper = mount(ProfileOutlookCard, {
      props: { ctx: makeContext(), zone: 'Europe/Berlin' },
      global: {
        stubs: {
          NuxtLink: {
            props: ['to'],
            template: '<a :href="typeof to === \'string\' ? to : to.path"><slot /></a>',
          },
        },
      },
    })
    await flushPromises()

    expect(scopedRpcMock).toHaveBeenCalledWith(expect.any(Object), 'analytics_report', {
      p_scope: 'personal',
      p_from: '2026-12-25',
      p_until: '2027-03-25',
      p_organisation_id: null,
    })
    expect(wrapper.text()).toContain('5')
    expect(wrapper.text()).toContain('7 Std.')
    expect(wrapper.text()).toContain('EUR')
    expect(wrapper.text()).toContain('USD')
    expect(wrapper.find('a[href="/finance/analytics"]').exists()).toBe(true)
    expect(wrapper.findAll('svg rect.fill-primary').length).toBe(2)
    expect(wrapper.html()).not.toContain('style=')
    wrapper.unmount()
  })

  it('renders empty state when future_minutes total is zero', async () => {
    scopedRpcMock.mockResolvedValue({
      ...samplePersonalReport,
      months: [{ ...samplePersonalReport.months[0]!, future_assignments: 0, future_minutes: 0 }],
    })
    const wrapper = mount(ProfileOutlookCard, {
      props: { ctx: makeContext(), zone: 'UTC' },
    })
    await flushPromises()
    expect(wrapper.text()).toContain('noch keine geplanten Unterrichtsstunden')
    wrapper.unmount()
  })
})

describe('router options', () => {
  it('wires /learning/analytics to /learning-analytics preserving query and hash', () => {
    const routes = routerOptions.routes([])
    const entry = routes.find((r) => r.path === '/learning/analytics')
    expect(entry).toBeDefined()
    const redirect = entry!.redirect as (to: { query: Record<string, string>; hash: string }) => unknown
    expect(redirect({ query: { scope: 'staff' }, hash: '#courses' })).toEqual({
      path: '/learning-analytics',
      query: { scope: 'staff' },
      hash: '#courses',
    })
  })
})
