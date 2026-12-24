import { getDaysInMonth } from 'date-fns'
import type { z } from 'zod'
import { addCalendarDays, parseCivilDate } from '../../shared/courses/instants'
import { calendarColorsSchema, calendarSwatches } from '../../shared/calendar/schema'
import type { Appointment } from './agenda'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'
import { getDateTimeFormatter } from './format-cache'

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
/** Literal Tailwind classes per calendar colour so the compiler keeps every variant. */
export const tones = {
  blue: { chip: 'border-l-calendar bg-calendar/15', dot: 'bg-calendar', border: 'border-calendar' },
  mint: {
    chip: 'border-l-calendar-mint bg-calendar-mint/15',
    dot: 'bg-calendar-mint',
    border: 'border-calendar-mint',
  },
  yellow: {
    chip: 'border-l-calendar-yellow bg-calendar-yellow/15',
    dot: 'bg-calendar-yellow',
    border: 'border-calendar-yellow',
  },
  peach: {
    chip: 'border-l-calendar-peach bg-calendar-peach/15',
    dot: 'bg-calendar-peach',
    border: 'border-calendar-peach',
  },
  lilac: {
    chip: 'border-l-calendar-lilac bg-calendar-lilac/15',
    dot: 'bg-calendar-lilac',
    border: 'border-calendar-lilac',
  },
  pink: {
    chip: 'border-l-calendar-pink bg-calendar-pink/15',
    dot: 'bg-calendar-pink',
    border: 'border-calendar-pink',
  },
  slate: {
    chip: 'border-l-calendar-slate bg-calendar-slate/15',
    dot: 'bg-calendar-slate',
    border: 'border-calendar-slate',
  },
} as const
export type Tone = keyof typeof tones
const swatchTones: Record<keyof typeof accents, Tone> = {
  calendarColorBlue: 'blue',
  calendarColorMint: 'mint',
  calendarColorYellow: 'yellow',
  calendarColorPeach: 'peach',
  calendarColorLilac: 'lilac',
  calendarColorPink: 'pink',
  calendarColorSlate: 'slate',
}
const rotation: Tone[] = ['blue', 'mint', 'yellow', 'peach', 'lilac', 'pink']
/** Saved preferences win; otherwise each course keeps a stable colour and categories differ. */
export function tone(item: Appointment, palette?: Palette): Tone {
  if (palette?.version && !item.published) {
    const key = item.customer
      ? 'customer_event_color'
      : item.personal
        ? 'personal_event_color'
        : 'assignment_event_color'
    return swatchTones[calendarSwatches[palette[key]]]
  }
  if (item.run) {
    let hash = 0
    for (const char of item.run) hash = (hash * 31 + char.charCodeAt(0)) >>> 0
    return rotation[hash % rotation.length]!
  }
  if (item.event) return 'pink'
  if (item.job) return 'peach'
  if (item.customer) return 'slate'
  return 'blue'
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
  const first = parseCivilDate(month + '-01')
  if (!first) throw new Error('invalid_month')
  const count = getDaysInMonth(new Date(first.year, first.month - 1, 15))
  return Array.from({ length: count }, (_, i) => addCalendarDays(`${month}-01`, i))
}
export function monthlyAppointments(days: string[], zone: string, rows: Appointment[]) {
  const result = new Map(days.map((day) => [day, [] as Appointment[]]))
  const date = getDateTimeFormatter('sv-SE', {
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
