import { z } from 'zod'
import { parseIsoOffsetEpochMs } from '../courses/instants'
import { calendarExportEventSchema } from './schema'
import type { GlobalEvent } from './publications-schema'

export { calendarExportEventSchema, calendarExportSchema } from './schema'
export type CalendarExportEvent = z.infer<typeof calendarExportEventSchema>
const calendarFileSchema = z.array(calendarExportEventSchema).max(10_000)
type CalendarEntry = Omit<CalendarExportEvent, 'kind'> & {
  kind: CalendarExportEvent['kind'] | 'global'
}

function text(value: string) {
  return value
    .replace(/\r\n?/g, '\n')
    .split('')
    .filter((char) => {
      const code = char.charCodeAt(0)
      return code === 9 || code === 10 || (code >= 32 && code !== 127)
    })
    .join('')
    .replace(/\\/g, '\\\\')
    .replace(/\n/g, '\\n')
    .replace(/;/g, '\\;')
    .replace(/,/g, '\\,')
}

// RFC 5545 limits content lines to 75 octets. Never split a UTF-8 character.
function fold(line: string) {
  let result = ''
  let length = 0
  for (const char of line) {
    const point = char.codePointAt(0)!
    const bytes = point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4
    if (length + bytes > 75) {
      result += '\r\n '
      length = 1
    }
    result += char
    length += bytes
  }
  return result
}

function instant(value: string) {
  const millis = parseIsoOffsetEpochMs(value)
  if (millis === null) throw new Error('Invalid calendar instant')
  const date = new Date(millis)
  const year = date.getUTCFullYear()
  if (!Number.isFinite(date.getTime()) || year < 0 || year > 9999) {
    throw new Error('Invalid calendar instant')
  }
  const y = String(year).padStart(4, '0')
  const m = String(date.getUTCMonth() + 1).padStart(2, '0')
  const d = String(date.getUTCDate()).padStart(2, '0')
  const hh = String(date.getUTCHours()).padStart(2, '0')
  const mm = String(date.getUTCMinutes()).padStart(2, '0')
  const ss = String(date.getUTCSeconds()).padStart(2, '0')
  return `${y}${m}${d}T${hh}${mm}${ss}Z`
}

function formatCalendar(events: CalendarEntry[], name: string, generatedAt: string, shortName: string) {
  const prodBrand = shortName.replace(/[\r\n/]+/g, ' ').trim() || 'Luminovia'
  const lines = [
    'BEGIN:VCALENDAR',
    'VERSION:2.0',
    `PRODID:-//${prodBrand}//Portal Calendar//DE`,
    'CALSCALE:GREGORIAN',
    // A deliberate file snapshot is not an iTIP scheduling transaction.
    // METHOD:PUBLISH would require an ORGANIZER (RFC 5546 section 3.2.1).
    `X-WR-CALNAME:${text(name)}`,
  ]
  let stamp: string | undefined
  for (const event of events) {
    if (Date.parse(event.ends_at) <= Date.parse(event.starts_at)) throw new Error('Invalid calendar interval')
    stamp ??= instant(generatedAt)
    lines.push(
      'BEGIN:VEVENT',
      `UID:${event.kind}.${event.id}@luminovia.org`,
      `DTSTAMP:${stamp}`,
      `DTSTART:${instant(event.starts_at)}`,
      `DTEND:${instant(event.ends_at)}`,
      `SUMMARY:${text(event.title)}`,
      `X-LUMINOVIA-TIME-ZONE:${text(event.time_zone)}`,
      'CLASS:PRIVATE',
      'TRANSP:OPAQUE',
      'END:VEVENT',
    )
  }
  return [...lines, 'END:VCALENDAR', ''].map(fold).join('\r\n')
}

export function calendarFile(
  input: CalendarExportEvent[],
  name: string,
  generatedAt = new Date().toISOString(),
  shortName = 'Luminovia',
) {
  return formatCalendar(calendarFileSchema.parse(input), name, generatedAt, shortName)
}

/** Serialize one visible publication without embedding the related link or its description. */
export function globalEventCalendarFile(
  event: GlobalEvent,
  name: string,
  generatedAt = new Date().toISOString(),
  shortName = 'Luminovia',
) {
  if (!event.published || event.archived_at !== null) throw new Error('The event must be published')
  const { id, title, starts_at, ends_at, time_zone } = event
  return formatCalendar(
    [{ id, title, starts_at, ends_at, time_zone, kind: 'global' }],
    name,
    generatedAt,
    shortName,
  )
}
