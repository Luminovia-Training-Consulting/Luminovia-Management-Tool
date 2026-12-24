/** Generate local teaching windows before resolving their instants in the intended course time zone. */

export const maxScheduleSessions = 60
const teachingWeekdays = [1, 2, 3, 4, 5, 6, 7] as const
type TeachingWeekday = (typeof teachingWeekdays)[number]
type TeachingWindow = { start: string; end: string }
type LocalTeachingSession = { starts_at: string; ends_at: string }

const dayMs = 86_400_000
const isoDay = /^\d{4}-\d{2}-\d{2}$/
const clock = /^(?:[01]\d|2[0-3]):[0-5]\d$/

function utcDate(year: number, month: number, day: number): Date {
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  return date
}

function isoDateUtc(date: Date): string {
  return `${String(date.getUTCFullYear()).padStart(4, '0')}-${String(date.getUTCMonth() + 1).padStart(2, '0')}-${String(date.getUTCDate()).padStart(2, '0')}`
}

function isoWeekdayUtc(date: Date): TeachingWeekday {
  const day = date.getUTCDay()
  return (day === 0 ? 7 : day) as TeachingWeekday
}

function calendarDate(value: string): Date {
  if (!isoDay.test(value)) throw new Error('invalid_schedule')
  const [year, month, day] = value.split('-').map(Number) as [number, number, number]
  const parsed = utcDate(year, month, day)
  if (parsed.getUTCFullYear() !== year || parsed.getUTCMonth() !== month - 1 || parsed.getUTCDate() !== day)
    throw new Error('invalid_schedule')
  return parsed
}

/** Read a short, explicit list of inclusions or exclusions without guessing a holiday region. */
export function scheduleDates(input: string): Date[] {
  const dates = [...new Set(input.split(/[\s,;]+/).filter(Boolean))]
  if (dates.length > maxScheduleSessions) throw new Error('invalid_schedule')
  return dates.map(calendarDate)
}

type TeachingSchedule = {
  weekdays: Partial<Record<TeachingWeekday, readonly TeachingWindow[]>>
  defaults: TeachingWindow
  excludedDates?: string
} & (
  | { kind: 'count'; firstDay: string; days: number; everyWeeks?: number }
  | { kind: 'range'; firstDay: string; lastDay: string; everyWeeks?: number }
  | { kind: 'dates'; dates: string }
)

/** Expand a bounded schedule into ordered non-overlapping local minute windows for review. */
export function teachingSchedule(plan: TeachingSchedule): LocalTeachingSession[] {
  const excluded = new Set(scheduleDates(plan.excludedDates ?? '').map(isoDateUtc))
  const windows = new Map<number, TeachingWindow[]>(
    teachingWeekdays.map((weekday) => {
      const slots = [...(plan.weekdays[weekday] ?? [])].sort((a, b) => a.start.localeCompare(b.start))
      if (
        slots.some(
          ({ start, end }, index) =>
            !clock.test(start) ||
            !clock.test(end) ||
            start >= end ||
            (index > 0 && slots[index - 1]!.end > start),
        )
      )
        throw new Error('invalid_schedule')
      return [weekday, slots]
    }),
  )
  const sessions: LocalTeachingSession[] = []

  // A count refers to teaching dates, not the number of windows on one date.
  function add(date: Date, selected: boolean) {
    const day = isoDateUtc(date)
    if (excluded.has(day)) return false
    const slots = windows.get(isoWeekdayUtc(date))!
    const effective = selected && slots.length === 0 ? [plan.defaults] : slots
    for (const { start, end } of effective) {
      if (sessions.length === maxScheduleSessions || !clock.test(start) || !clock.test(end) || start >= end)
        throw new Error('invalid_schedule')
      sessions.push({ starts_at: `${day}T${start}`, ends_at: `${day}T${end}` })
    }
    return effective.length > 0
  }

  if (plan.kind === 'dates') {
    for (const date of scheduleDates(plan.dates).sort((a, b) => a.getTime() - b.getTime())) {
      add(date, true)
    }
  } else {
    const first = calendarDate(plan.firstDay)
    const last = plan.kind === 'range' ? calendarDate(plan.lastDay) : null
    const every = plan.everyWeeks ?? 1
    const days = plan.kind === 'count' ? plan.days : null
    const firstMs = first.getTime()
    const lastMs = last?.getTime() ?? Infinity
    if (
      (last && (lastMs < firstMs || (lastMs - firstMs) / dayMs > 1460)) ||
      (days !== null && (!Number.isInteger(days) || days < 1 || days > maxScheduleSessions)) ||
      !Number.isInteger(every) ||
      every < 1 ||
      every > 4 ||
      ![...windows.values()].some((slots) => slots.length > 0)
    )
      throw new Error('invalid_schedule')
    // These are UTC calendar dates, not instants in the delivery zone.
    // Step straight to selected weekdays in active weeks. This avoids
    // constructing and diffing thousands of unused dates for sparse plans.
    const weekStart = firstMs - (isoWeekdayUtc(first) - 1) * dayMs
    const selectedWeekdays = teachingWeekdays.filter((day) => windows.get(day)!.length > 0)
    // The first week can be partial. Every subsequent active week
    // supplies a date unless it uses at least one of the exclusions.
    const weeks =
      days === null ? Math.floor((lastMs - weekStart) / (7 * every * dayMs)) + 1 : 1 + days + excluded.size
    let count = 0
    for (let week = 0; week < weeks; week++) {
      for (const weekday of selectedWeekdays) {
        const at = weekStart + (week * every * 7 + weekday - 1) * dayMs
        if (at < firstMs || at > lastMs) continue
        const date = new Date(at)
        if (date.getUTCFullYear() > 9999) throw new Error('invalid_schedule')
        if (add(date, false)) count++
        if (count === days) return sessions
      }
    }
  }
  if (sessions.length === 0) throw new Error('invalid_schedule')
  return sessions
}
