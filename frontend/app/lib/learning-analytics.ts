import type { TableColumn } from '@nuxt/ui'
import {
  addDays,
  addMonths,
  differenceInCalendarDays,
  endOfMonth,
  format,
  isValid,
  parseISO,
  startOfMonth,
  subMonths,
} from 'date-fns'
import { buildCsv, csvCell, downloadCsv, downloadJson } from './csv-export'
import { financeCurrencies } from './finance'
import type { ChartSeries } from './finance-charts'
import {
  analyticsReportSchema,
  learningAnalyticsAccessSchema,
  learningAnalyticsReportSchema,
  learningAssessmentFields,
  learningCourseStatus,
  learningReportStatus,
  type AnalyticsReport,
  type AnalyticsScope,
  type LearningAnalyticsAccess,
  type LearningAnalyticsReport,
  type LearningReportStatus,
} from './finance-report-schema'
import type { AppLocale } from './i18n'

export {
  analyticsReportSchema,
  csvCell,
  learningAnalyticsAccessSchema,
  learningAnalyticsReportSchema,
  learningAssessmentFields,
  learningCourseStatus,
  learningReportStatus,
}
export type {
  AnalyticsReport,
  AnalyticsScope,
  LearningAnalyticsAccess,
  LearningAnalyticsReport,
  LearningReportStatus,
}

export const LEARNING_ANALYTICS_PAGE_SIZE = 25
export const LEARNING_ANALYTICS_MAX_DAYS = 731
export const LEARNING_PRESETS = ['around', 'historyYear', 'nextQuarter'] as const
export type LearningAnalyticsPreset = (typeof LEARNING_PRESETS)[number]
export type LearningAnalyticsPeriod = { from: string; through: string }

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/
const SCOPE_ORDER: readonly AnalyticsScope[] = ['staff', 'company', 'personal']
const ASSESSMENT_BAR_WIDTH = 48

function resolveZoneToday(now: string | Date, zone: string): Date | null {
  if (typeof now === 'string' && ISO_DATE_RE.test(now)) {
    const parsed = parseISO(now)
    return isValid(parsed) && format(parsed, 'yyyy-MM-dd') === now ? parsed : null
  }
  const instant = typeof now === 'string' ? parseISO(now) : now
  if (!isValid(instant)) return null
  const safeZone = zone.trim() || 'UTC'
  let formatter: Intl.DateTimeFormat
  try {
    formatter = new Intl.DateTimeFormat('en-CA', {
      timeZone: safeZone,
      calendar: 'iso8601',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
    })
  } catch (error) {
    if (!(error instanceof RangeError)) throw error
    formatter = new Intl.DateTimeFormat('en-CA', {
      timeZone: 'UTC',
      calendar: 'iso8601',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
    })
  }
  let year = ''
  let month = ''
  let day = ''
  for (const part of formatter.formatToParts(instant)) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
  }
  const iso = `${year}-${month}-${day}`
  if (!ISO_DATE_RE.test(iso)) return null
  const parsed = parseISO(iso)
  return isValid(parsed) ? parsed : null
}

function parseStrictIsoDate(value: string): Date | null {
  if (!ISO_DATE_RE.test(value)) return null
  const parsed = parseISO(value)
  return isValid(parsed) && format(parsed, 'yyyy-MM-dd') === value ? parsed : null
}

/** Compute inclusive start/end calendar dates in `zone` using `date-fns`. */
export function learningAnalyticsPreset(
  preset: LearningAnalyticsPreset,
  now: string | Date = new Date(),
  zone = 'UTC',
): LearningAnalyticsPeriod {
  const today = resolveZoneToday(now, zone)
  if (!today) return { from: '', through: '' }
  const monthStart = startOfMonth(today)
  const ranges: Record<LearningAnalyticsPreset, readonly [Date, Date]> = {
    around: [startOfMonth(subMonths(monthStart, 5)), endOfMonth(addMonths(monthStart, 6))],
    historyYear: [startOfMonth(subMonths(monthStart, 11)), today],
    nextQuarter: [today, addDays(today, 89)],
  }
  const [from, through] = ranges[preset]
  return {
    from: format(from, 'yyyy-MM-dd'),
    through: format(through, 'yyyy-MM-dd'),
  }
}

/** Convert an inclusive filter period to the API's exclusive `p_until` date, or `null` if invalid. */
export function learningPeriodUntil(period: LearningAnalyticsPeriod): string | null {
  const from = parseStrictIsoDate(period.from)
  const through = parseStrictIsoDate(period.through)
  if (!from || !through) return null
  if (period.from < '1900-01-01' || period.through >= '2200-01-01') return null
  const days = differenceInCalendarDays(through, from)
  if (days < 0 || days >= LEARNING_ANALYTICS_MAX_DAYS) return null
  return format(addDays(through, 1), 'yyyy-MM-dd')
}

export function learningReportPages(total: number): number {
  if (!Number.isFinite(total) || total <= 0) return 1
  return Math.max(1, Math.ceil(total / LEARNING_ANALYTICS_PAGE_SIZE))
}

export function learningRate(count: number, total: number): number | null {
  if (!Number.isFinite(count) || !Number.isFinite(total) || total <= 0) return null
  return Math.min(100, Math.max(0, (count / total) * 100))
}

export function learningRateLabel(count: number, total: number, locale: string): string {
  const rate = learningRate(count, total)
  if (rate === null) return '—'
  return new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 0 }).format(rate / 100)
}

export function formatLearningMonthLabel(monthIso: string, locale: string): string {
  const date = new Date(`${monthIso}T00:00:00Z`)
  if (Number.isNaN(date.getTime())) return monthIso
  return new Intl.DateTimeFormat(locale, { month: 'short', year: '2-digit', timeZone: 'UTC' }).format(date)
}

export function formatLearningDate(iso: string | null, zone: string, locale: string): string {
  if (!iso) return '—'
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return '—'
  try {
    return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone: zone || 'UTC' }).format(date)
  } catch (error) {
    if (!(error instanceof RangeError)) throw error
    return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone: 'UTC' }).format(date)
  }
}

export function formatLearningNumber(value: number, locale: string, maximumFractionDigits = 0): string {
  if (!Number.isFinite(value)) return '—'
  return new Intl.NumberFormat(locale, { maximumFractionDigits }).format(value)
}

export function formatLearningHours(minutes: number, locale: string): string {
  if (!Number.isFinite(minutes)) return '—'
  const value = minutes / 60
  return new Intl.NumberFormat(locale, { style: 'unit', unit: 'hour', maximumFractionDigits: 1 }).format(
    value,
  )
}

export function learningScopeOptions(
  access: LearningAnalyticsAccess,
  fixedScope?: AnalyticsScope,
): {
  scopes: AnalyticsScope[]
  defaultScope: AnalyticsScope | undefined
  companies: LearningAnalyticsAccess['organisations']
} {
  const companies = access.organisations.filter((org) => org.company)
  const scopes = SCOPE_ORDER.filter((scope) => {
    if (fixedScope && scope !== fixedScope) return false
    if (scope === 'company') return access.staff ? companies.length > 0 : companies.length === 1
    return access[scope]
  })
  return {
    scopes,
    defaultScope: scopes[0],
    companies,
  }
}

export function buildLearningCourseTrendSeries(
  months: readonly LearningAnalyticsReport['months'][number][],
  labels: { finished: string; upcoming: string },
): { series: ChartSeries[]; hasData: boolean } {
  const hasData = months.some((entry) => entry.finished > 0 || entry.upcoming > 0)
  return {
    hasData,
    series: [
      { key: 'finished', label: labels.finished, values: months.map((entry) => entry.finished) },
      { key: 'upcoming', label: labels.upcoming, values: months.map((entry) => entry.upcoming) },
    ],
  }
}

export function buildLearningParticipationSeries(
  months: readonly LearningAnalyticsReport['months'][number][],
  labels: { enrolments: string; completions: string },
): ChartSeries[] {
  return [
    { key: 'enrolments', label: labels.enrolments, values: months.map((entry) => entry.enrolments) },
    { key: 'completions', label: labels.completions, values: months.map((entry) => entry.completions) },
  ]
}

export function buildLearningAttendanceDonut(
  totals: LearningAnalyticsReport['totals'],
  labels: { present: string; absent: string },
): {
  entries: { label: string; value: number }[]
  total: number
  presentRate: number | null
  excused: number
} {
  const total = totals.present + totals.absent
  return {
    entries:
      total > 0
        ? [
            { label: labels.present, value: totals.present },
            { label: labels.absent, value: totals.absent },
          ]
        : [],
    total,
    presentRate: learningRate(totals.present, total),
    excused: totals.excused,
  }
}

/** Clamp a 0..100 percentage onto an SVG bar width without inline styles. */
export function buildAssessmentPercentBarWidth(
  value: number | null | undefined,
  maxWidth = ASSESSMENT_BAR_WIDTH,
): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || value <= 0) return 0
  return Math.round((Math.min(100, value) / 100) * maxWidth * 100) / 100
}

export type LearningAssessmentRow = {
  course_id: string
  course_title: string
  course_status: LearningAnalyticsReport['courses'][number]['status']
} & Record<(typeof learningAssessmentFields)[number], number | null>

export function buildLearningAssessmentRows(report: LearningAnalyticsReport): LearningAssessmentRow[] | null {
  const assessment = report.assessment
  if (!assessment?.courses.length) return null
  const byCourse = new Map(assessment.courses.map((entry) => [entry.course_id, entry]))
  const rows: LearningAssessmentRow[] = []
  for (const course of report.courses) {
    const entry = byCourse.get(course.id)
    if (!entry) continue
    rows.push({
      course_id: course.id,
      course_title: course.title,
      course_status: course.status,
      quiz_learners: entry.quiz_learners,
      quiz_attempts: entry.quiz_attempts,
      quiz_passes: entry.quiz_passes,
      quiz_best_average: entry.quiz_best_average,
      published_grades: entry.published_grades,
      published_grade_average: entry.published_grade_average,
      submission_learners: entry.submission_learners,
      submission_attempts: entry.submission_attempts,
      released_reviews: entry.released_reviews,
      competency_learners: entry.competency_learners,
      competency_decisions: entry.competency_decisions,
    })
  }
  return rows.length ? rows : null
}

const LEARNING_EXPORT_BASE_FIELDS = [
  'enrolments',
  'completions',
  'certificates',
  'sessions',
  'minutes',
  'present',
  'absent',
  'excused',
] as const

export function buildLearningExportTable(report: LearningAnalyticsReport, period: LearningAnalyticsPeriod) {
  const byCourse = new Map(report.assessment?.courses.map((entry) => [entry.course_id, entry]))
  const assessment = report.assessment
  const headers: string[] = [
    'course',
    'organisation',
    'class_name',
    'status',
    'course_start',
    'report_from',
    'report_through',
    'time_zone',
    ...LEARNING_EXPORT_BASE_FIELDS,
    ...(assessment ? ['metric_version', 'minimum_learner_count', ...learningAssessmentFields] : []),
  ]
  const rows = report.courses.map((course) => {
    const measures = byCourse.get(course.id)
    return [
      course.title,
      course.organisation,
      course.class_name ?? '',
      course.status,
      course.starts_at ?? '',
      period.from,
      period.through,
      report.time_zone,
      ...LEARNING_EXPORT_BASE_FIELDS.map((field) => course[field]),
      ...(assessment
        ? [
            assessment.metric_version,
            assessment.minimum_learner_count,
            ...learningAssessmentFields.map((field) => measures?.[field] ?? ''),
          ]
        : []),
    ]
  })
  return { headers, rows }
}

export function buildLearningAnalyticsCsv(
  report: LearningAnalyticsReport,
  period: LearningAnalyticsPeriod,
  page: number,
): { filename: string; headers: string[]; rows: (string | number)[][]; csv: string } {
  const { headers, rows } = buildLearningExportTable(report, period)
  return {
    filename: `luminovia-learning-analytics-${period.from}-${period.through}-p${page}.csv`,
    headers,
    rows,
    csv: buildCsv(headers, rows),
  }
}

export function buildLearningAnalyticsJson(
  report: LearningAnalyticsReport,
  period: LearningAnalyticsPeriod,
  page: number,
  scope: AnalyticsScope,
  organisationId: string | null,
) {
  return {
    filename: `luminovia-learning-analytics-${period.from}-${period.through}-p${page}.json`,
    payload: {
      schema_version: 'luminovia.learning-analytics/1',
      scope,
      organisation_id: organisationId,
      period,
      page,
      report,
    },
  }
}

export function downloadLearningAnalyticsCsv(
  report: LearningAnalyticsReport,
  period: LearningAnalyticsPeriod,
  page: number,
): void {
  const { headers, rows } = buildLearningExportTable(report, period)
  if (!rows.length) return
  downloadCsv(`luminovia-learning-analytics-${period.from}-${period.through}-p${page}.csv`, headers, rows)
}

export function downloadLearningAnalyticsJson(
  report: LearningAnalyticsReport,
  period: LearningAnalyticsPeriod,
  page: number,
  scope: AnalyticsScope,
  organisationId: string | null,
): void {
  const { filename, payload } = buildLearningAnalyticsJson(report, period, page, scope, organisationId)
  downloadJson(payload, filename)
}

/** Reject any non-personal field leaked in a personal-scope analytics payload. */
export function assertPersonalAnalyticsReport(report: AnalyticsReport): AnalyticsReport {
  for (const month of report.months) {
    if (month.open_positions !== null) throw new Error('analytics_scope')
    for (const entry of Object.values(month.currencies)) {
      if (!entry) continue
      if (
        entry.known_platform_margin != null ||
        entry.customer_cash !== null ||
        entry.past_gross !== null ||
        entry.future_gross !== null ||
        entry.missing_gross !== null
      ) {
        throw new Error('analytics_scope')
      }
    }
  }
  return report
}

export type ProfileOutlookSummary = {
  starts: number
  minutes: number
  hours: number
  fees: { currency: string; cents: number; amount: number; formatted: string }[]
  months: { month: string; label: string; assignments: number; hours: number }[]
  series: ChartSeries[]
  hasDuration: boolean
}

export function summarizeProfileOutlook(
  report: AnalyticsReport,
  locale: string,
  seriesLabel: string,
): ProfileOutlookSummary {
  const starts = report.months.reduce((sum, row) => sum + row.future_assignments, 0)
  const minutes = report.months.reduce((sum, row) => sum + row.future_minutes, 0)
  const fees = financeCurrencies.flatMap((currency) => {
    const amounts = report.months.map((row) => row.currencies[currency]?.future_net)
    if (!amounts.some((amount) => typeof amount === 'number' && amount !== 0)) return []
    const cents = amounts.reduce<number>((sum, amount) => sum + Math.round((amount ?? 0) * 100), 0)
    const amount = cents / 100
    return [
      {
        currency,
        cents,
        amount,
        formatted: new Intl.NumberFormat(locale, { style: 'currency', currency }).format(amount),
      },
    ]
  })
  const months = report.months.map((row) => ({
    month: row.month,
    label: formatLearningMonthLabel(row.month, locale),
    assignments: row.future_assignments,
    hours: Math.round((row.future_minutes / 60) * 100) / 100,
  }))
  return {
    starts,
    minutes,
    hours: Math.round((minutes / 60) * 100) / 100,
    fees,
    months,
    series: [{ key: 'future_hours', label: seriesLabel, values: months.map((entry) => entry.hours) }],
    hasDuration: minutes > 0,
  }
}

export function learningIntlLocale(locale: AppLocale): string {
  return locale === 'en' ? 'en-GB' : 'de-DE'
}

export function learningStatusLabels(locale: AppLocale): Record<LearningReportStatus, string> {
  const en = locale === 'en'
  return {
    all: en ? 'All statuses' : 'Alle Status',
    draft: en ? 'Draft' : 'Entwurf',
    upcoming: en ? 'Upcoming' : 'Bevorstehend',
    running: en ? 'In progress' : 'Läuft',
    finished: en ? 'Finished' : 'Beendet',
    archived: en ? 'Archived' : 'Archiviert',
  }
}

export function learningScopeLabels(locale: AppLocale): Record<AnalyticsScope, string> {
  const en = locale === 'en'
  return {
    staff: en ? 'Course management' : 'Kursverwaltung',
    company: en ? 'Company' : 'Unternehmen',
    personal: en ? 'My courses' : 'Meine Kurse',
  }
}

export function learningPresetItems(locale: AppLocale, hasCustom: boolean) {
  const en = locale === 'en'
  const labels: Record<LearningAnalyticsPreset | 'custom', string> = {
    around: en ? 'Around the current month' : 'Rund um den aktuellen Monat',
    historyYear: en ? 'Last twelve months to date' : 'Letzte zwölf Monate bis heute',
    nextQuarter: en ? 'Next 90 days' : 'Nächste 90 Tage',
    custom: en ? 'Custom' : 'Benutzerdefiniert',
  }
  return [
    ...(hasCustom ? [{ value: 'custom', label: labels.custom }] : []),
    ...LEARNING_PRESETS.map((value) => ({ value, label: labels[value] })),
  ]
}

export function learningAssessmentLabels(
  locale: AppLocale,
): Record<(typeof learningAssessmentFields)[number], string> {
  const en = locale === 'en'
  return {
    quiz_learners: en ? 'Quiz learners' : 'Quiz-Teilnehmende',
    quiz_attempts: en ? 'Quiz attempts' : 'Quizversuche',
    quiz_passes: en ? 'Quiz passes' : 'Quiz bestanden',
    quiz_best_average: en ? 'Mean best quiz (%)' : 'Quiz-Bestwert (%)',
    published_grades: en ? 'Published grades' : 'Freig. Noten',
    published_grade_average: en ? 'Mean grade (%)' : 'Notenschnitt (%)',
    submission_learners: en ? 'Submission learners' : 'Abgabe-Teilnehmende',
    submission_attempts: en ? 'Submissions' : 'Abgaben',
    released_reviews: en ? 'Released reviews' : 'Freig. Bewertungen',
    competency_learners: en ? 'Competency learners' : 'Kompetenz-TN',
    competency_decisions: en ? 'Competency decisions' : 'Kompetenzentsch.',
  }
}

export function buildLearningKpiCards(totals: LearningAnalyticsReport['totals'], locale: AppLocale) {
  const intl = learningIntlLocale(locale)
  const en = locale === 'en'
  const n = (v: number) => formatLearningNumber(v, intl, 0)
  return [
    { label: en ? 'Courses' : 'Kurse', value: n(totals.courses), tone: 'blue' as const },
    { label: en ? 'Upcoming' : 'Bevorstehend', value: n(totals.upcoming), tone: 'sky' as const },
    { label: en ? 'Participants' : 'Teilnehmende', value: n(totals.participants), tone: 'mint' as const },
    { label: en ? 'Enrolments' : 'Anmeldungen', value: n(totals.enrolments), tone: 'lilac' as const },
    {
      label: en ? 'Completions' : 'Abschlüsse',
      value: n(totals.completions),
      hint: learningRateLabel(totals.completions, totals.enrolments, intl),
      tone: 'mint' as const,
    },
    { label: en ? 'Certificates' : 'Zertifikate', value: n(totals.certificates), tone: 'peach' as const },
    { label: en ? 'Sessions' : 'Termine', value: n(totals.sessions), tone: 'blue' as const },
    {
      label: en ? 'Course time' : 'Kurszeit',
      value: formatLearningHours(totals.minutes, intl),
      tone: 'sky' as const,
    },
    {
      label: en ? 'Attendance rate' : 'Anwesenheit',
      value: learningRateLabel(totals.present, totals.present + totals.absent, intl),
      tone: 'lilac' as const,
    },
  ]
}

export type LearningChartTableRow = { id: string; month: string; values: Record<string, string> }

export function buildLearningChartTableRows(
  months: readonly LearningAnalyticsReport['months'][number][],
  labels: readonly string[],
  series: readonly ChartSeries[],
  intlLocale: string,
): LearningChartTableRow[] {
  return months.map((entry, idx) => ({
    id: entry.month,
    month: labels[idx] ?? entry.month,
    values: Object.fromEntries(
      series.map((item) => [
        item.key,
        item.values[idx] == null ? '—' : formatLearningNumber(item.values[idx]!, intlLocale, 0),
      ]),
    ),
  }))
}

export const LEARNING_TABLE_UI = {
  root: 'overflow-x-auto',
  th: 'px-3 py-2 whitespace-nowrap text-xs',
  td: 'px-3 py-2 whitespace-nowrap text-sm tabular-nums',
} as const

type LearningCourseRow = LearningAnalyticsReport['courses'][number]

export function buildLearningSeriesColumns(
  series: readonly ChartSeries[],
  locale: AppLocale,
): TableColumn<LearningChartTableRow>[] {
  return [
    { accessorKey: 'month', header: locale === 'en' ? 'Month' : 'Monat' },
    ...series.map((item) => ({
      id: item.key,
      header: item.label,
      cell: ({ row }: { row: { original: LearningChartTableRow } }) => row.original.values[item.key] ?? '—',
    })),
  ]
}

export function buildLearningChartsViewModel(report: LearningAnalyticsReport, locale: AppLocale) {
  const intl = learningIntlLocale(locale)
  const en = locale === 'en'
  const fmtCount = (v: number) => formatLearningNumber(v, intl, 0)
  const fmtDec = (v: number) => formatLearningNumber(v, intl, 2)
  const fmtHours = (m: number) => formatLearningHours(m, intl)
  const fmtRate = (c: number, total: number) => learningRateLabel(c, total, intl)
  const monthLabels = report.months.map((entry) => formatLearningMonthLabel(entry.month, intl))
  const courseTrend = buildLearningCourseTrendSeries(report.months, {
    finished: en ? 'Finished' : 'Beendet',
    upcoming: en ? 'Upcoming' : 'Bevorstehend',
  })
  const participationSeries = buildLearningParticipationSeries(report.months, {
    enrolments: en ? 'Enrolments' : 'Teilnahmen',
    completions: en ? 'Completions' : 'Abschlüsse',
  })
  const attendanceDonut = buildLearningAttendanceDonut(report.totals, {
    present: en ? 'Present' : 'Anwesend',
    absent: en ? 'Absent' : 'Abwesend',
  })
  const assessmentLabels = learningAssessmentLabels(locale)
  const courseColumns: TableColumn<LearningCourseRow>[] = [
    { id: 'title', header: en ? 'Course' : 'Kurs', meta: { class: { td: 'whitespace-normal min-w-48' } } },
    { id: 'status', header: 'Status' },
    {
      id: 'starts_at',
      header: en ? 'Start' : 'Kursstart',
      cell: ({ row }) => formatLearningDate(row.original.starts_at, report.time_zone, intl),
    },
    {
      id: 'enrolments',
      header: en ? 'Enrolments' : 'Teilnahmen',
      cell: ({ row }) => fmtCount(row.original.enrolments),
    },
    {
      id: 'completions',
      header: en ? 'Completions' : 'Abschlüsse',
      cell: ({ row }) => fmtCount(row.original.completions),
    },
    {
      id: 'certificates',
      header: en ? 'Certificates' : 'Zertifikate',
      cell: ({ row }) => fmtCount(row.original.certificates),
    },
    {
      id: 'sessions',
      header: en ? 'Sessions' : 'Termine',
      cell: ({ row }) => fmtCount(row.original.sessions),
    },
    { id: 'minutes', header: en ? 'Hours' : 'Zeit', cell: ({ row }) => fmtHours(row.original.minutes) },
    {
      id: 'attendance',
      header: en ? 'Attendance' : 'Anwesenheit',
      cell: ({ row }) => fmtRate(row.original.present, row.original.present + row.original.absent),
    },
  ]
  const assessmentColumns: TableColumn<LearningAssessmentRow>[] = [
    { id: 'course', header: en ? 'Course' : 'Kurs', meta: { class: { td: 'whitespace-normal min-w-44' } } },
    ...learningAssessmentFields.map((field): TableColumn<LearningAssessmentRow> => ({
      id: field,
      header: assessmentLabels[field],
      cell: ({ row }) => (row.original[field] === null ? '—' : fmtDec(row.original[field]!)),
    })),
  ]
  return {
    pages: learningReportPages(report.totals.courses),
    statusLabels: learningStatusLabels(locale) as Record<string, string>,
    kpis: buildLearningKpiCards(report.totals, locale),
    monthLabels,
    courseTrend,
    participationSeries,
    attendanceDonut,
    assessmentRows: buildLearningAssessmentRows(report),
    courseColumns,
    assessmentColumns,
    courseTrendRows: buildLearningChartTableRows(report.months, monthLabels, courseTrend.series, intl),
    participationRows: buildLearningChartTableRows(report.months, monthLabels, participationSeries, intl),
    courseTrendColumns: buildLearningSeriesColumns(courseTrend.series, locale),
    participationColumns: buildLearningSeriesColumns(participationSeries, locale),
    fmtCount,
    fmtDec,
    barPct: (value: number | null) => buildAssessmentPercentBarWidth(value),
    avgFields: [
      { id: 'quiz_best_average', cls: 'fill-primary' },
      { id: 'published_grade_average', cls: 'fill-success' },
    ] as const,
  }
}
