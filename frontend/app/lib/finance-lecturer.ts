import {
  endOfMonth,
  endOfQuarter,
  endOfYear,
  format,
  startOfMonth,
  startOfQuarter,
  startOfYear,
  subDays,
  subMonths,
  subYears,
} from 'date-fns'
import { z } from 'zod'
import { parseCivilDate, validZone } from '../../shared/courses/instants'
import { getDateTimeFormatter } from './format-cache'
import type { FinanceRequest } from './finance-routes'
import { reportUntil } from './finance-reports'
import {
  staffLecturerFinanceAccountsSchema,
  staffLecturerFinanceAssignmentPageSchema,
  staffLecturerFinanceReportSchema,
  visibleLecturerFinance,
  visibleLecturerFinanceAssignments,
  type StaffLecturerFinanceAssignmentPage,
} from './finance-lecturer-schema'
type Period = { from: string; through: string }
export async function financeAccounts(request: FinanceRequest, search: string) {
  return staffLecturerFinanceAccountsSchema.parse(
    await request('staff_lecturer_finance_accounts', { p_search: z.string().trim().max(100).parse(search) }),
  )
}
export async function lecturerDetails(
  request: FinanceRequest,
  lecturer: string,
  period: Period,
  gross: boolean,
  all = false,
  previous?: StaffLecturerFinanceAssignmentPage,
) {
  if (!reportUntil(period.from, period.through) || (previous && !previous.next_cursor))
    throw new Error('invalid_selection')
  // The lecturer data source uses an inclusive end date, unlike analytics_report.
  const args = { p_lecturer_id: z.uuid().parse(lecturer), p_from: period.from, p_until: period.through }
  const items = previous ? [...previous.items] : []
  const claims = new Set(items.map((item) => item.claim_id))
  let cursor = previous?.next_cursor ?? null,
    summary = previous?.summary ?? null,
    canGross = gross && previous?.can_gross !== false
  do {
    const page = staffLecturerFinanceAssignmentPageSchema.parse(
      await request('staff_lecturer_finance_assignments', {
        ...args,
        ...(cursor && { p_after_at: cursor.at, p_after_claim_id: cursor.claim_id }),
      }),
    )
    if (
      Boolean(page.summary) === Boolean(cursor) ||
      (page.next_cursor && page.next_cursor.claim_id !== page.items.at(-1)?.claim_id)
    )
      throw new Error('invalid_assignment_page')
    canGross = canGross && page.can_gross !== false
    summary = summary ?? page.summary
    if (!summary) throw new Error('missing_assignment_summary')
    for (const item of page.items) {
      if (claims.has(item.claim_id)) throw new Error('duplicate_assignment')
      claims.add(item.claim_id)
      items.push(item)
    }
    cursor = page.next_cursor
    if (cursor ? items.length >= summary.assignments : items.length !== summary.assignments)
      throw new Error('changed_assignment_page')
  } while (all && cursor)
  // Recheck the report after pagination in case finance privileges changed.
  const data = staffLecturerFinanceReportSchema.parse(await request('staff_lecturer_finance_report', args))
  if (data.lecturer.id !== lecturer) throw new Error('wrong_lecturer')
  const report = visibleLecturerFinance(data, canGross)
  const assignments = visibleLecturerFinanceAssignments(
    { items, summary, next_cursor: cursor, can_gross: report.can_gross },
    report.can_gross,
  )
  return { report, assignments }
}

export type LecturerPreset = 'year' | 'previousYear' | 'rolling' | 'quarter' | 'previousMonth'
export const lecturerPresetLabels: Record<LecturerPreset, string> = {
  year: 'Dieses Jahr',
  previousYear: 'Letztes Jahr',
  rolling: 'Letzte 12 Monate',
  quarter: 'Dieses Quartal',
  previousMonth: 'Letzter Monat',
}
function localAnchorFromEpoch(ms: number, zone: string): Date {
  const parts = getDateTimeFormatter('en-US', {
    timeZone: zone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(ms)
  let year = 0
  let month = 0
  let day = 0
  for (const part of parts) {
    if (part.type === 'year') year = Number(part.value)
    else if (part.type === 'month') month = Number(part.value)
    else if (part.type === 'day') day = Number(part.value)
  }
  return new Date(year, month - 1, day, 12)
}

/** Inclusive date ranges for the quick period buttons. */
export function lecturerPeriod(preset: LecturerPreset, now: string | Date, zone = 'UTC'): Period {
  const safeZone = validZone(zone) ? zone : 'UTC'
  let anchor: Date
  if (typeof now === 'string') {
    const civil = parseCivilDate(now)
    if (civil) {
      anchor = new Date(civil.year, civil.month - 1, civil.day, 12)
    } else {
      const ms = Date.parse(now)
      if (!Number.isFinite(ms)) return { from: '', through: '' }
      anchor = localAnchorFromEpoch(ms, safeZone)
    }
  } else {
    const ms = now.getTime()
    if (!Number.isFinite(ms)) return { from: '', through: '' }
    anchor = localAnchorFromEpoch(ms, safeZone)
  }
  const monthStart = startOfMonth(anchor)
  const yearStart = startOfYear(anchor)
  const ranges: Record<LecturerPreset, readonly [Date, Date]> = {
    year: [yearStart, endOfYear(anchor)],
    previousYear: [subYears(yearStart, 1), subDays(yearStart, 1)],
    rolling: [subMonths(monthStart, 11), endOfMonth(anchor)],
    quarter: [startOfQuarter(anchor), endOfQuarter(anchor)],
    previousMonth: [subMonths(monthStart, 1), subDays(monthStart, 1)],
  }
  const [from, through] = ranges[preset]
  return { from: format(from, 'yyyy-MM-dd'), through: format(through, 'yyyy-MM-dd') }
}

type LecturerMonth = { month: string; currencies: readonly { currency: string; [key: string]: unknown }[] }
export const lecturerMeasures = {
  confirmed_fee: 'Honorar',
  invoiced: 'Berechnet',
  paid: 'Bezahlt',
  outstanding: 'Offen',
} as const
export type LecturerMeasure = keyof typeof lecturerMeasures

export function lecturerCurrencies(months: readonly LecturerMonth[]): string[] {
  return [...new Set(months.flatMap((month) => month.currencies.map((entry) => entry.currency)))]
}

/** One value per month for a currency and measure; months without that currency count as 0. */
export function lecturerMonthValues(
  months: readonly LecturerMonth[],
  currency: string,
  measure: LecturerMeasure,
): number[] {
  return months.map((month) => {
    const value = Number(month.currencies.find((entry) => entry.currency === currency)?.[measure])
    return Number.isFinite(value) ? value : 0
  })
}
