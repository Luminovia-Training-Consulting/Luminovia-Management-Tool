import { csvCell } from './finance-csv'
import { saveBlob } from './document-download'
import type {
  StaffLecturerFinanceReport,
  StaffLecturerFinanceAssignmentPage,
} from './finance-lecturer-schema'
type AnalyticsPeriod = { from: string; through: string }
const schemaVersion = 'luminovia.lecturer-finance/2'
const financialColumns = ['confirmed_fee', 'invoiced', 'outstanding', 'paid', 'invoice_count'] as const
const grossColumns = ['gross', 'platform', 'missing_gross'] as const
const assignmentColumns = [
  'claim_id',
  'job_id',
  'title',
  'starts_at',
  'ends_at',
  'state',
  'company_internal',
  'fee_in_period',
] as const
type Format = 'csv' | 'json'

/** Preserve verified decimal values as numbers in spreadsheets, even for negative cash flows. */
function exactQuantity(value: string | number | null) {
  const text = String(value ?? '')
  return /^-?\d+(?:\.\d+)?$/.test(text) ? `"${text}"` : '""'
}

/** Use distinct row types for report totals, periodic currencies and named assignments. */
function financeCsv(
  report: StaffLecturerFinanceReport,
  period: AnalyticsPeriod,
  assignments: StaffLecturerFinanceAssignmentPage['items'],
) {
  const columns = report.can_gross ? [...financialColumns, ...grossColumns] : financialColumns
  const header = [
    'schema_version',
    'lecturer_id',
    'lecturer_name',
    'from',
    'through',
    'time_zone',
    'record_type',
    'month',
    'currency',
    'assignments',
    'sessions',
    'teaching_minutes',
    ...columns,
    ...assignmentColumns,
  ]
    .map(csvCell)
    .join(',')
  const identity = [
    schemaVersion,
    report.lecturer.id,
    report.lecturer.display_name,
    period.from,
    period.through,
    report.time_zone,
  ].map(csvCell)
  const rows = [header]
  const noAssignment = assignmentColumns.map(() => '""')
  const append = (bucket: StaffLecturerFinanceReport['totals'], month?: string) => {
    rows.push(
      [
        ...identity,
        ...[month ? 'monthly_activity' : 'total_activity', month, ''].map(csvCell),
        ...[bucket.assignments, bucket.sessions, bucket.teaching_minutes].map(exactQuantity),
        ...columns.map(() => '""'),
        ...noAssignment,
      ].join(','),
    )
    for (const entry of bucket.currencies) {
      rows.push(
        [
          ...identity,
          ...[month ? 'monthly_currency' : 'total_currency', month, entry.currency].map(csvCell),
          '""',
          '""',
          '""',
          ...columns.map((column) => exactQuantity(entry[column])),
          ...noAssignment,
        ].join(','),
      )
    }
  }
  append(report.totals)
  for (const month of report.months) append(month, month.month)
  for (const item of assignments) {
    rows.push(
      [
        ...identity,
        ...['assignment', '', item.currency].map(csvCell),
        '""',
        exactQuantity(item.sessions),
        exactQuantity(item.teaching_minutes),
        ...columns.map((column) =>
          exactQuantity(
            column === 'confirmed_fee' || column === 'gross' || column === 'platform' ? item[column] : null,
          ),
        ),
        ...assignmentColumns.map((column) => csvCell(item[column])),
      ].join(','),
    )
  }
  return '\uFEFF' + rows.join('\r\n')
}

/** Render the two exports and discard late results when selection or authorisation changes. */

export function saveLecturerFinance(
  report: StaffLecturerFinanceReport,
  { items, summary }: StaffLecturerFinanceAssignmentPage,
  period: AnalyticsPeriod,
  format: Format,
) {
  if (!navigator.onLine) throw new Error('offline')
  const json = format === 'json'
  const content = json
    ? JSON.stringify(
        {
          schema_version: schemaVersion,
          period,
          report,
          assignments: { items, summary },
        },
        null,
        2,
      ) + '\n'
    : financeCsv(report, period, items)
  saveBlob(
    new Blob([content], {
      type: json ? 'application/json' : 'text/csv;charset=utf-8',
    }),
    `luminovia-lecturer-finance-${period.from}-${period.through}.${format}`,
  )
}
