import {
  type AnalyticsReport,
  type LearningAnalyticsReport,
  learningAssessmentFields,
} from './finance-report-schema'
import type { FinanceScope } from './finance-routes'
import { csvText } from './finance-csv'
import { saveBlob } from './document-download'
type AnalyticsPeriod = { from: string; through: string }
type FinanceReportSelection = { scope: FinanceScope; organisation: string | null; period: AnalyticsPeriod }
const workloadColumns = [
  'past_assignments',
  'future_assignments',
  'past_minutes',
  'future_minutes',
  'open_positions',
] as const
const moneyColumns = [
  'past_net',
  'future_net',
  'past_gross',
  'future_gross',
  'missing_gross',
  'lecturer_cash',
  'customer_cash',
  'known_platform_margin',
] as const

/** Workload occurs once per month. Currency rows carry only financial values to avoid multiplying counts. */
export function financeCsvRows(report: AnalyticsReport, selection: FinanceReportSelection) {
  const { scope, organisation, period } = selection
  const emptyWorkload = workloadColumns.map(() => null)
  const emptyMoney = moneyColumns.map(() => null)
  return [
    [
      'scope',
      'organisation_id',
      'from',
      'through',
      'time_zone',
      'month',
      'history',
      'forecast',
      'row_type',
      'currency',
      ...workloadColumns,
      ...moneyColumns,
    ],
    ...report.months.flatMap((month) => {
      const periodFields = [
        scope,
        organisation,
        period.from,
        period.through,
        report.time_zone,
        month.month,
        month.history,
        month.forecast,
      ]
      return [
        [...periodFields, 'workload', null, ...workloadColumns.map((column) => month[column]), ...emptyMoney],
        ...Object.entries(month.currencies).map(([currency, values]) => [
          ...periodFields,
          'currency',
          currency,
          ...emptyWorkload,
          ...moneyColumns.map((column) => values[column]),
        ]),
      ]
    }),
  ]
}

const baseFields = [
  'enrolments',
  'completions',
  'certificates',
  'sessions',
  'minutes',
  'present',
  'absent',
  'excused',
] as const

export function learningExportRows(report: LearningAnalyticsReport, period: AnalyticsPeriod) {
  const assessmentByCourse = new Map(report.assessment?.courses.map((values) => [values.course_id, values]))
  const assessmentColumns = report.assessment ? learningAssessmentFields : []
  const headers = [
    'course',
    'company',
    'class',
    'status',
    'courseStart',
    'reportStart',
    'reportEnd',
    'reportZone',
    ...baseFields,
    ...(report.assessment ? ['metricVersion', ...assessmentColumns] : []),
  ]
  const rows = report.courses.map((course) => {
    const assessment = assessmentByCourse.get(course.id)
    return [
      course.title,
      course.organisation,
      course.class_name,
      course.status,
      course.starts_at ?? null,
      period.from,
      period.through,
      report.time_zone,
      ...baseFields.map((field) => course[field]),
      ...(report.assessment
        ? [report.assessment.metric_version, ...assessmentColumns.map((field) => assessment?.[field] ?? null)]
        : []),
    ]
  })
  return { headers, rows }
}

export function downloadReport(
  report: { learning?: LearningAnalyticsReport; analytics?: AnalyticsReport },
  selection: FinanceReportSelection,
  page: number,
  format: 'csv' | 'json',
) {
  const { scope, period, organisation } = selection
  if (!navigator.onLine) throw new Error('offline')
  if (report.learning) {
    if (format !== 'csv' || !report.learning.courses.length) throw new Error('empty_page')
    const { headers, rows } = learningExportRows(report.learning, period)
    saveBlob(
      new Blob([csvText([headers, ...rows])], { type: 'text/csv;charset=utf-8' }),
      'lms-' + period.from + '-' + period.through + '-' + page + '.csv',
    )
    return
  }
  if (!report.analytics) throw new Error('missing_report')
  const data =
    format === 'csv'
      ? csvText(financeCsvRows(report.analytics, selection))
      : JSON.stringify(
          {
            schema_version: 'luminovia.finance-analytics/1',
            scope,
            organisation_id: organisation,
            period,
            report: report.analytics,
          },
          null,
          2,
        ) + '\n'
  saveBlob(
    new Blob([data], { type: format === 'csv' ? 'text/csv;charset=utf-8' : 'application/json' }),
    'luminovia-finance-analytics-' + scope + '-' + period.from + '-' + period.through + '.' + format,
  )
}
