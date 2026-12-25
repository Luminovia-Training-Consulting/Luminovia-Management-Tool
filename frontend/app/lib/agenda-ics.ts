import { addMonths, format, parseISO } from 'date-fns'
import { z } from 'zod'
import type { AgendaCategoryFilter } from '~/components/molecules/AgendaSearchBar.vue'
import { dayKey, type Appointment } from '~/lib/agenda'
import type { AgendaSourceName } from '~/lib/agenda-cache'
import { saveBlob } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { calendarFile, globalEventCalendarFile } from '../../shared/calendar/ical'
import { validZone } from '../../shared/courses/dates'
import { safeRandomUuid } from './random-uuid'

const sourceLabels: Record<AgendaSourceName, string> = {
  courses: 'Kurstermine',
  events: 'Veranstaltungen',
  personal: 'Persönliche Termine',
  assignments: 'Aufträge',
}

export function formatAgendaSourceList(sources: Iterable<AgendaSourceName>): string {
  const labels = [...sources].map((source) => sourceLabels[source])
  if (labels.length <= 1) return labels[0] ?? 'Termine'
  if (labels.length === 2) return `${labels[0]} und ${labels[1]}`
  return `${labels.slice(0, -1).join(', ')} und ${labels.at(-1)}`
}

export function emptyAgendaMessage(courses: boolean): string {
  return courses
    ? 'Keine Kurstermine oder Veranstaltungen in diesem Zeitraum.'
    : 'Keine persönlichen Termine oder bestätigten Aufträge in diesem Zeitraum.'
}

export function matchesAgendaCategory(row: Appointment, category: AgendaCategoryFilter): boolean {
  if (category === 'all') return true
  if (category === 'personal') return Boolean(row.personal)
  if (category === 'assignment') return Boolean(row.job)
  if (category === 'course') return Boolean(row.run && !row.job)
  return Boolean(row.published)
}

export function isoDayInZone(iso: string, timeZone: string): string {
  const instant = parseISO(iso)
  if (Number.isNaN(instant.getTime())) return ''
  if (timeZone) {
    try {
      const parts = getDateTimeFormatter('en-US', {
        timeZone,
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        calendar: 'gregory',
        numberingSystem: 'latn',
      }).formatToParts(instant)
      const year = parts.find((part) => part.type === 'year')?.value
      const monthPart = parts.find((part) => part.type === 'month')?.value
      const dayPart = parts.find((part) => part.type === 'day')?.value
      if (year && monthPart && dayPart) {
        return `${year.padStart(4, '0')}-${monthPart}-${dayPart}`
      }
    } catch {
      // Fall back to local calendar day if the provided time zone is unsupported.
    }
  }
  return dayKey(instant)
}

export function shiftIsoDayByMonths(isoDay: string, offset: number): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(isoDay)
  if (!match) {
    const parsed = parseISO(isoDay)
    if (Number.isNaN(parsed.getTime())) return isoDay
    parsed.setHours(12, 0, 0, 0)
    return format(addMonths(parsed, offset), 'yyyy-MM-dd')
  }
  const anchor = new Date(0)
  // Anchor at local noon before setting the date so midnight DST transitions never shift the day.
  anchor.setHours(12, 0, 0, 0)
  anchor.setFullYear(Number(match[1]), Number(match[2]) - 1, Number(match[3]))
  return format(addMonths(anchor, offset), 'yyyy-MM-dd')
}

export function exportAppointmentIcs(item: Appointment, zone: string): void {
  if (item.event) {
    saveBlob(
      new Blob([globalEventCalendarFile(item.event, 'Veranstaltung')], {
        type: 'text/calendar;charset=utf-8',
      }),
      'veranstaltung.ics',
    )
    return
  }
  const rawId = item.id.replace(/^course-/, '')
  const safeId = z.uuid().safeParse(rawId).success ? rawId : safeRandomUuid()
  const safeZone = zone || Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
  const ics = calendarFile(
    [
      {
        id: safeId,
        kind: item.personal ? 'private' : 'assignment',
        title: item.title || 'Termin',
        starts_at: item.start,
        ends_at: item.end,
        time_zone: safeZone,
      },
    ],
    item.title || 'Termin',
  )
  const fileName = item.run ? 'kurs.ics' : item.job ? 'auftrag.ics' : 'termin.ics'
  saveBlob(new Blob([ics], { type: 'text/calendar;charset=utf-8' }), fileName)
}

export function exportVisibleAppointmentsIcs(items: readonly Appointment[], zone: string, shared: boolean) {
  const candidateZone = zone || Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
  const safeZone = validZone(candidateZone) ? candidateZone : 'UTC'
  const valid = items
    .filter((item) => Date.parse(item.end) > Date.parse(item.start))
    .map((item) => {
      const rawId = item.id.replace(/^course-/, '')
      const safeId = z.uuid().safeParse(rawId).success ? rawId : safeRandomUuid()
      const eventZone = item.event?.time_zone
      return {
        id: safeId,
        kind: (item.personal ? 'private' : 'assignment') as 'private' | 'assignment',
        title: item.title || 'Termin',
        starts_at: item.start,
        ends_at: item.end,
        time_zone: eventZone && validZone(eventZone) ? eventZone : safeZone,
      }
    })
  if (!valid.length) return false
  const ics = calendarFile(valid, shared ? 'Kurse & Veranstaltungen' : 'Meine Termine')
  const fileName = shared ? 'kalender-kurse.ics' : 'kalender-termine.ics'
  saveBlob(new Blob([ics], { type: 'text/calendar;charset=utf-8' }), fileName)
  return true
}
