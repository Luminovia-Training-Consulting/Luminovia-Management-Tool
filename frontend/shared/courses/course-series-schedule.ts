import { resolveScheduleWindow } from './dates.ts'
import { teachingSchedule } from './schedule.ts'
import type { SeriesRun } from './course-series-schema.ts'

/** Suggest exact future sessions from wall-clock dates in the selected course zone. */
export function courseSeriesSessions(
  input: {
    firstDay: string
    days: number
    start: string
    end: string
    weekdays: number[]
    excludedDates: string
    zone: string
  },
  now = Date.now(),
): SeriesRun['sessions'] | null {
  if (input.weekdays.some((day) => !Number.isInteger(day) || day < 1 || day > 7)) return null
  const defaults = { start: input.start, end: input.end }
  try {
    const local = teachingSchedule({
      kind: 'count',
      firstDay: input.firstDay,
      days: input.days,
      defaults,
      weekdays: Object.fromEntries(input.weekdays.map((day) => [day, [defaults]])),
      excludedDates: input.excludedDates,
    })
    const sessions = local.map((slot) => resolveScheduleWindow({ ...slot, time_zone: input.zone }))
    return sessions.every((slot): slot is NonNullable<typeof slot> =>
      Boolean(slot && Date.parse(slot.starts_at) > now),
    )
      ? sessions
      : null
  } catch {
    return null
  }
}
