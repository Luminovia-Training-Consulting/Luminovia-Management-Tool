import { formatUtcDate } from '../courses/dates'
import { parseIsoOffsetEpochMs, validZone } from '../courses/instants'

export type AnalyticsPeriod = { from: string; through: string }
export type ForecastWindow =
  | '30'
  | '60'
  | '90'
  | 'currentQuarter'
  | 'quarter'
  | 'currentYear'
  | 'nextYear'
  | 'year'

const dayMs = 86_400_000
const isoDatePattern = /^(\d{4})-(\d{2})-(\d{2})$/
const civilDateFormatters = new Map<string, Intl.DateTimeFormat>()
const maxCivilDateFormatters = 32

function utcDate(year: number, month: number, day: number): Date {
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  return date
}

function daysInUtcMonth(year: number, month: number): number {
  return utcDate(year, month + 1, 0).getUTCDate()
}

function isoDateUtc(date: Date): string {
  const year = date.getUTCFullYear()
  if (year < 0 || year > 9999) return ''
  return `${String(year).padStart(4, '0')}-${String(date.getUTCMonth() + 1).padStart(2, '0')}-${String(date.getUTCDate()).padStart(2, '0')}`
}

function addDaysUtc(date: Date, days: number): Date {
  const next = new Date(date.getTime())
  next.setUTCDate(next.getUTCDate() + days)
  return next
}

function addMonthsUtc(date: Date, months: number): Date {
  const totalMonths = date.getUTCFullYear() * 12 + date.getUTCMonth() + months
  const targetYear = Math.floor(totalMonths / 12)
  const targetMonth = (totalMonths % 12) + 1
  const day = Math.min(date.getUTCDate(), daysInUtcMonth(targetYear, targetMonth))
  return utcDate(targetYear, targetMonth, day)
}

function startOfQuarterUtc(date: Date): Date {
  const quarterMonth = Math.floor(date.getUTCMonth() / 3) * 3 + 1
  return utcDate(date.getUTCFullYear(), quarterMonth, 1)
}

function parseCivilDateUtc(value: string): Date | null {
  const match = isoDatePattern.exec(value)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  if (month < 1 || month > 12 || day < 1) return null
  const date = utcDate(year, month, day)
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day
    ? date
    : null
}

function calendarDateInZone(epochMs: number, zone: string): Date | null {
  let formatter = civilDateFormatters.get(zone)
  if (!formatter) {
    try {
      formatter = new Intl.DateTimeFormat('en-US', {
        timeZone: zone,
        calendar: 'iso8601',
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
      })
    } catch (error) {
      if (!(error instanceof RangeError)) throw error
      return null
    }
    if (civilDateFormatters.size >= maxCivilDateFormatters) {
      civilDateFormatters.delete(civilDateFormatters.keys().next().value!)
    }
    civilDateFormatters.set(zone, formatter)
  }
  let year = 0
  let month = 0
  let day = 0
  for (const part of formatter.formatToParts(epochMs)) {
    if (part.type === 'year') year = Number(part.value)
    else if (part.type === 'month') month = Number(part.value)
    else if (part.type === 'day') day = Number(part.value)
  }
  if (!month || !day) return null
  return utcDate(year, month, day)
}

function resolveCalendarDate(now: string | Date, zone: string): Date | null {
  if (typeof now === 'string') {
    if (isoDatePattern.test(now)) return parseCivilDateUtc(now)
    if (!validZone(zone)) return null
    const epochMs = parseIsoOffsetEpochMs(now)
    return epochMs === null ? null : calendarDateInZone(epochMs, zone)
  }
  const epochMs = now.getTime()
  if (!Number.isFinite(epochMs) || !validZone(zone)) return null
  return calendarDateInZone(epochMs, zone)
}

/** Present inclusive report dates without shifting them into the browser's time zone. */
export function reportDateLabel(period: AnalyticsPeriod, locale: string) {
  return `${formatUtcDate(period.from, locale)} – ${formatUtcDate(period.through, locale)}`
}

/** Forecast dates use exclusive bounds and calendar-aware quarter/year windows. */
export function forecastPeriod(
  window: ForecastWindow,
  year: number,
  now: string | Date,
  zone = 'UTC',
): { from: string; until: string } {
  const today = resolveCalendarDate(now, zone)
  if (!today) return { from: '', until: '' }
  if (window === 'year' || window === 'currentYear' || window === 'nextYear') {
    const selectedYear = window === 'year' ? year : today.getUTCFullYear() + (window === 'nextYear' ? 1 : 0)
    if (!Number.isInteger(selectedYear) || selectedYear < 1 || selectedYear > 9999) {
      return { from: '', until: '' }
    }
    return {
      from: isoDateUtc(utcDate(selectedYear, 1, 1)),
      until: isoDateUtc(utcDate(selectedYear + 1, 1, 1)),
    }
  }
  if (window === 'quarter' || window === 'currentQuarter') {
    const from = addMonthsUtc(startOfQuarterUtc(today), window === 'quarter' ? 3 : 0)
    return {
      from: isoDateUtc(from),
      until: isoDateUtc(addMonthsUtc(from, 3)),
    }
  }
  const days = Number(window)
  return {
    from: isoDateUtc(today),
    until: isoDateUtc(addDaysUtc(today, days)),
  }
}

export const analyticsPresets = ['around', 'historyYear', 'nextQuarter', 'nextCalendarYear'] as const
export const staffAnalyticsPresets = ['yearToDate', 'previousQuarter'] as const
export type AnalyticsPreset = (typeof analyticsPresets)[number] | (typeof staffAnalyticsPresets)[number]

export function analyticsPreset(preset: AnalyticsPreset, now: string | Date, zone = 'UTC'): AnalyticsPeriod {
  const today = resolveCalendarDate(now, zone)
  if (!today) return { from: '', through: '' }
  const month = utcDate(today.getUTCFullYear(), today.getUTCMonth() + 1, 1)
  const quarter = startOfQuarterUtc(today)
  const thisYear = utcDate(today.getUTCFullYear(), 1, 1)
  const nextYear = utcDate(today.getUTCFullYear() + 1, 1, 1)
  const ranges: Record<AnalyticsPreset, readonly [Date, Date]> = {
    around: [addMonthsUtc(month, -5), addDaysUtc(addMonthsUtc(month, 7), -1)],
    historyYear: [addMonthsUtc(month, -11), today],
    nextQuarter: [today, addDaysUtc(today, 89)],
    nextCalendarYear: [nextYear, utcDate(today.getUTCFullYear() + 1, 12, 31)],
    yearToDate: [thisYear, today],
    previousQuarter: [addMonthsUtc(quarter, -3), addDaysUtc(quarter, -1)],
  }
  const [from, through] = ranges[preset]
  return { from: isoDateUtc(from), through: isoDateUtc(through) }
}

/** Convert the inclusive date shown in the filter to the API's exclusive bound. */
export function analyticsUntil(period: AnalyticsPeriod) {
  const from = parseCivilDateUtc(period.from)
  const through = parseCivilDateUtc(period.through)
  if (
    !from ||
    !through ||
    period.from < '1900-01-01' ||
    period.through >= '2200-01-01' ||
    through.getTime() < from.getTime() ||
    (through.getTime() - from.getTime()) / dayMs >= 731
  )
    return null
  return isoDateUtc(addDaysUtc(through, 1))
}
