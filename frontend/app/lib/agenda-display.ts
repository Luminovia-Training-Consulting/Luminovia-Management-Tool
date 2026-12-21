import { DateTime } from 'luxon'
import type { z } from 'zod'
import { calendarColorsSchema, calendarSwatches } from '../../shared/calendar/schema'
import type { Appointment } from './agenda'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'

export type Palette = z.infer<typeof calendarColorsSchema>
export const accents = {
  calendarColorBlue: ['Blau', 'border-calendar'],
  calendarColorMint: ['Mint', 'border-calendar-mint'],
  calendarColorYellow: ['Gelb', 'border-calendar-yellow'],
  calendarColorPeach: ['Pfirsich', 'border-calendar-peach'],
  calendarColorLilac: ['Flieder', 'border-calendar-lilac'],
  calendarColorPink: ['Rosa', 'border-calendar-pink'],
  calendarColorSlate: ['Schiefer', 'border-calendar-slate'],
} as const
export function accent(item: Appointment, palette?: Palette) {
  if (!palette || !palette.version || item.published) return 'border-calendar'
  const key = item.customer
    ? 'customer_event_color'
    : item.personal
      ? 'personal_event_color'
      : 'assignment_event_color'
  return accents[calendarSwatches[palette[key]]][1]
}
export async function readColors(ctx: TemplateContext) {
  return calendarColorsSchema.parse(await courseRpc(ctx, 'get_my_calendar_color_preferences'))
}
export async function saveColors(ctx: TemplateContext, draft: Palette) {
  const { version, personal_event_color, assignment_event_color, customer_event_color } =
    calendarColorsSchema.parse(draft)
  const saved = calendarColorsSchema.parse(
    await courseRpc(ctx, 'save_my_calendar_color_preferences', {
      p_expected_version: version,
      p_personal_event_color: personal_event_color,
      p_assignment_event_color: assignment_event_color,
      p_customer_event_color: customer_event_color,
    }),
  )
  if (saved.version <= version) throw new Error('unconfirmed')
  return saved
}
export function monthDays(month: string) {
  const first = DateTime.fromISO(month + '-01', { zone: 'UTC' })
  if (!first.isValid) throw new Error('invalid_month')
  return Array.from({ length: first.daysInMonth }, (_, i) => first.plus({ days: i }).toISODate()!)
}
export function monthlyAppointments(days: string[], zone: string, rows: Appointment[]) {
  const result = new Map(days.map((day) => [day, [] as Appointment[]]))
  const date = new Intl.DateTimeFormat('sv-SE', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    timeZone: zone,
  })
  for (const row of rows) {
    const start = date.format(new Date(row.start))
    const end = date.format(Math.max(Date.parse(row.start), Date.parse(row.end) - 1))
    if (start === end) result.get(start)?.push(row)
    else for (const day of days) if (day >= start && day <= end) result.get(day)?.push(row)
  }
  return result
}
