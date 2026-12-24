import { saveBlob } from './document-download'

export interface CourseIcsEvent {
  uid: string
  startsAt: string
  endsAt: string
  summary: string
  location?: string | null
  timeZone?: string | null
}

export interface CourseIcsCalendar {
  prodId: string
  calendarName: string
  events: readonly CourseIcsEvent[]
  generatedAt?: string
}

/** Escape RFC 5545 TEXT property values and strip disallowed control characters. */
export function escapeIcsText(value: string): string {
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

/** Fold an iCalendar content line to at most 75 UTF-8 octets per RFC 5545 section 3.1. */
export function foldIcsLine(line: string): string {
  let result = ''
  let bytes = 0
  for (const char of line) {
    const point = char.codePointAt(0)
    if (point === undefined) continue
    const size = point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4
    if (bytes + size > 75) {
      result += '\r\n '
      bytes = 1
    }
    result += char
    bytes += size
  }
  return result
}

/** Format an ISO timestamp as UTC iCalendar date-time (`YYYYMMDDTHHMMSSZ`). */
export function formatIcsUtc(iso: string): string | null {
  const ms = Date.parse(iso)
  if (!Number.isFinite(ms)) return null
  return new Date(ms)
    .toISOString()
    .replace(/[-:]/g, '')
    .replace(/\.\d{3}Z$/, 'Z')
}

/** Serialize course events as a folded RFC 5545 VCALENDAR string, skipping invalid intervals. */
export function buildCourseIcs(calendar: CourseIcsCalendar): string {
  const stamp = formatIcsUtc(calendar.generatedAt ?? new Date().toISOString()) ?? ''
  const lines = [
    'BEGIN:VCALENDAR',
    'VERSION:2.0',
    `PRODID:${calendar.prodId}`,
    'CALSCALE:GREGORIAN',
    `X-WR-CALNAME:${escapeIcsText(calendar.calendarName)}`,
  ]
  for (const event of calendar.events) {
    const start = formatIcsUtc(event.startsAt)
    const end = formatIcsUtc(event.endsAt)
    if (!start || !end || Date.parse(event.endsAt) <= Date.parse(event.startsAt)) continue
    lines.push(
      'BEGIN:VEVENT',
      `UID:${event.uid}`,
      `DTSTAMP:${stamp}`,
      `DTSTART:${start}`,
      `DTEND:${end}`,
      `SUMMARY:${escapeIcsText(event.summary)}`,
      ...(event.location ? [`LOCATION:${escapeIcsText(event.location)}`] : []),
      ...(event.timeZone ? [`X-LUMINOVIA-TIME-ZONE:${escapeIcsText(event.timeZone)}`] : []),
      'END:VEVENT',
    )
  }
  lines.push('END:VCALENDAR', '')
  return lines.map(foldIcsLine).join('\r\n')
}

/** Build and trigger a browser download for a course `.ics` calendar file. */
export function downloadCourseIcs(calendar: CourseIcsCalendar, filename: string): void {
  if (!calendar.events.length) return
  const ics = buildCourseIcs(calendar)
  saveBlob(new Blob([ics], { type: 'text/calendar;charset=utf-8' }), filename)
}
