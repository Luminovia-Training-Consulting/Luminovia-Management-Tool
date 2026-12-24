import { zonedInstant } from '../courses/dates'

export type LocalScheduleEntry = { starts_at: string; ends_at: string }

export type RecurrenceRule = {
  frequency: 'daily' | 'weekly' | 'monthly' | 'yearly'
  interval: number
  weekdays?: number[]
  monthlyPattern?: 'day-of-month' | 'weekday'
  end: { type: 'count'; count: number } | { type: 'until'; date: string }
}

export class RecurrenceError extends Error {
  constructor(
    readonly reason: 'anchor' | 'rule' | 'limit' | 'local-time',
    readonly localTime?: string,
  ) {
    super(reason)
  }
}

const dayMs = 86_400_000
const localDatePattern = /^(\d{4})-(\d{2})-(\d{2})$/
const localMinutePattern = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/

function utcDate(year: number, month: number, day: number): Date {
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  return date
}

function daysInUtcMonth(year: number, month: number): number {
  return utcDate(year, month + 1, 0).getUTCDate()
}

function addDaysUtc(day: Date, days: number): Date {
  const next = new Date(day.getTime())
  next.setUTCDate(next.getUTCDate() + days)
  return next
}

function isoWeekdayUtc(day: Date): number {
  const weekday = day.getUTCDay()
  return weekday === 0 ? 7 : weekday
}

function formatLocalMinute(day: Date, hour: number, minute: number): string {
  const y = String(day.getUTCFullYear()).padStart(4, '0')
  const m = String(day.getUTCMonth() + 1).padStart(2, '0')
  const d = String(day.getUTCDate()).padStart(2, '0')
  const hh = String(hour).padStart(2, '0')
  const mm = String(minute).padStart(2, '0')
  return `${y}-${m}-${d}T${hh}:${mm}`
}

function parseLocalDate(value: string): Date | null {
  // UTC is only the arithmetic frame for these wall-clock values.
  const match = localDatePattern.exec(value)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  if (year < 1 || month < 1 || month > 12 || day < 1) return null
  const date = utcDate(year, month, day)
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day
    ? date
    : null
}

function parseLocalMinute(value: string) {
  const match = localMinutePattern.exec(value)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const dayNum = Number(match[3])
  const hour = Number(match[4])
  const minute = Number(match[5])
  if (year < 1 || month < 1 || month > 12 || dayNum < 1 || hour > 23 || minute > 59) return null
  const day = utcDate(year, month, dayNum)
  if (day.getUTCFullYear() !== year || day.getUTCMonth() !== month - 1 || day.getUTCDate() !== dayNum)
    return null
  const ms = day.getTime() + (hour * 60 + minute) * 60_000
  return { day, hour, minute, ms }
}

/** Expand and validate a finite series without changing its local start/end times. */
export function expandRecurrence(
  anchor: LocalScheduleEntry,
  zone: string,
  rule: RecurrenceRule,
  max: number,
): LocalScheduleEntry[] {
  const start = parseLocalMinute(anchor.starts_at)
  const end = parseLocalMinute(anchor.ends_at)
  if (!start || !end || end.ms <= start.ms) throw new RecurrenceError('anchor')
  const count = rule.end.type === 'count' ? rule.end.count : null
  const until = rule.end.type === 'until' ? parseLocalDate(rule.end.date) : null
  if (!Number.isInteger(rule.interval) || rule.interval < 1 || rule.interval > 52)
    throw new RecurrenceError('rule')
  if (
    (count !== null && (!Number.isInteger(count) || count < 2)) ||
    (rule.end.type === 'until' && (!until || until.getTime() < start.day.getTime()))
  )
    throw new RecurrenceError('rule')
  if (count !== null && count > max) throw new RecurrenceError('limit')

  const firstDay = start.day
  const nights = Math.round((end.day.getTime() - firstDay.getTime()) / dayMs)
  const dates: Date[] = []
  const add = (day: Date) => {
    if (day.getUTCFullYear() > 9999 || (until && day.getTime() > until.getTime())) return false
    if (dates.length >= max) throw new RecurrenceError('limit')
    dates.push(day)
    return dates.length !== count
  }
  add(firstDay)
  const weekday = isoWeekdayUtc(firstDay)
  if (rule.frequency === 'weekly') {
    const days = [...new Set(rule.weekdays ?? [weekday])].sort((a, b) => a - b)
    if (days.length === 0 || days.some((day) => !Number.isInteger(day) || day < 1 || day > 7))
      throw new RecurrenceError('rule')
    const monday = addDaysUtc(firstDay, -(weekday - 1))
    weekly: for (let week = 0; ; week += rule.interval) {
      const first = addDaysUtc(monday, week * 7)
      for (const day of days) {
        const occurrence = addDaysUtc(first, day - 1)
        if (occurrence.getTime() > firstDay.getTime() && !add(occurrence)) break weekly
      }
    }
  } else {
    const ordinal = Math.floor((firstDay.getUTCDate() - 1) / 7)
    for (let step = rule.interval; ; step += rule.interval) {
      let next: Date
      if (rule.frequency === 'daily') {
        next = addDaysUtc(firstDay, step)
      } else if (rule.frequency === 'yearly') {
        const targetYear = firstDay.getUTCFullYear() + step
        const firstMonth = firstDay.getUTCMonth() + 1
        const firstDate = firstDay.getUTCDate()
        const clampedDay = Math.min(firstDate, daysInUtcMonth(targetYear, firstMonth))
        next = utcDate(targetYear, firstMonth, clampedDay)
        if (
          next.getUTCFullYear() <= 9999 &&
          (!until || next.getTime() <= until.getTime()) &&
          clampedDay !== firstDate
        )
          continue
      } else {
        const totalMonths = firstDay.getUTCFullYear() * 12 + firstDay.getUTCMonth() + step
        const targetYear = Math.floor(totalMonths / 12)
        const targetMonth = (totalMonths % 12) + 1
        const month = utcDate(targetYear, targetMonth, 1)
        if (month.getUTCFullYear() > 9999 || (until && month.getTime() > until.getTime())) break
        const day =
          rule.monthlyPattern === 'weekday'
            ? 1 + ((weekday - isoWeekdayUtc(month) + 7) % 7) + ordinal * 7
            : firstDay.getUTCDate()
        if (day > daysInUtcMonth(targetYear, targetMonth)) continue
        next = utcDate(targetYear, targetMonth, day)
      }
      if (!add(next)) break
    }
  }
  if (dates.length < 2 || (count !== null && dates.length !== count)) throw new RecurrenceError('rule')

  return dates.map((day) => {
    const endDay = addDaysUtc(day, nights)
    if (endDay.getUTCFullYear() > 9999) throw new RecurrenceError('rule')
    const starts_at = formatLocalMinute(day, start.hour, start.minute)
    const ends_at = formatLocalMinute(endDay, end.hour, end.minute)
    const instantStart = zonedInstant(starts_at, zone)
    if (!instantStart) throw new RecurrenceError('local-time', starts_at)
    const instantEnd = zonedInstant(ends_at, zone)
    if (!instantEnd || Date.parse(instantEnd) <= Date.parse(instantStart))
      throw new RecurrenceError('local-time', ends_at)
    return { starts_at, ends_at }
  })
}
