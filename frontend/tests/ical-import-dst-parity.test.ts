import { describe, expect, it } from 'vitest'
import { DateTime } from 'luxon'
import { firstLocalInstant } from '../shared/courses/dates'
import {
  addCalendarDays,
  diffCalendarDays,
  formatUtcIso,
  parseIsoOffsetEpochMs,
  startOfLocalDayEpochMs,
  zonedWallClockToFirstEpochMs,
} from '../shared/courses/instants'
import { parseCalendarImport } from '../shared/calendar/import-ical'

describe('zero-Luxon DST helpers parity with Luxon', () => {
  const zones = ['UTC', 'Europe/Berlin', 'America/New_York', 'Asia/Tokyo', 'Australia/Lord_Howe']
  const cases = [
    { year: 2026, month: 1, day: 15, hour: 9, minute: 30, second: 0 },
    { year: 2026, month: 3, day: 8, hour: 2, minute: 30, second: 0 }, // US spring-forward gap
    { year: 2026, month: 3, day: 29, hour: 2, minute: 30, second: 0 }, // EU spring-forward gap
    { year: 2026, month: 4, day: 5, hour: 1, minute: 30, second: 0 }, // Lord Howe autumn fold
    { year: 2026, month: 7, day: 1, hour: 23, minute: 59, second: 59 },
    { year: 2026, month: 10, day: 4, hour: 2, minute: 15, second: 0 }, // Lord Howe 30m spring-forward gap
    { year: 2026, month: 10, day: 25, hour: 2, minute: 30, second: 0 }, // EU autumn fold
    { year: 2026, month: 11, day: 1, hour: 1, minute: 30, second: 0 }, // US autumn fold
    { year: 2024, month: 2, day: 29, hour: 0, minute: 0, second: 0 }, // leap day
  ]

  for (const zone of zones) {
    for (const parts of cases) {
      it(`matches Luxon in ${zone} for ${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute}`, () => {
        const expected = firstLocalInstant(DateTime.fromObject(parts, { zone })).toUTC().toISO()
        const actualMs = zonedWallClockToFirstEpochMs(parts, zone)
        expect(actualMs).not.toBeNull()
        expect(formatUtcIso(actualMs!)).toBe(expected)
      })
    }
  }

  it('rejects invalid calendar dates and non-IANA zones', () => {
    expect(
      zonedWallClockToFirstEpochMs(
        { year: 2026, month: 2, day: 29, hour: 9, minute: 0, second: 0 },
        'Europe/Berlin',
      ),
    ).toBeNull()
    expect(
      zonedWallClockToFirstEpochMs(
        { year: 2026, month: 4, day: 31, hour: 9, minute: 0, second: 0 },
        'Europe/Berlin',
      ),
    ).toBeNull()
    expect(
      zonedWallClockToFirstEpochMs({ year: 2026, month: 1, day: 1, hour: 9, minute: 0, second: 0 }, '+02:00'),
    ).toBeNull()
  })

  it('parses strict ISO offset instants and civil day arithmetic', () => {
    expect(parseIsoOffsetEpochMs('2026-03-29T04:00:00+02:00')).toBe(Date.parse('2026-03-29T02:00:00.000Z'))
    expect(parseIsoOffsetEpochMs('2026-02-30T10:00:00Z')).toBeNull()
    expect(parseIsoOffsetEpochMs('2026-03-29T04:00:00')).toBeNull()
    expect(addCalendarDays('2024-02-28', 1)).toBe('2024-02-29')
    expect(addCalendarDays('2026-12-31', 1)).toBe('2027-01-01')
    expect(diffCalendarDays('2026-01-01', '2026-01-10')).toBe(9)
    expect(formatUtcIso(startOfLocalDayEpochMs('2026-10-25', 'Europe/Berlin')!)).toBe(
      firstLocalInstant(DateTime.fromISO('2026-10-25', { zone: 'Europe/Berlin' }))
        .toUTC()
        .toISO(),
    )
  })

  it('expands recurring ICS events across EU autumn fold accurately', () => {
    const ics = [
      'BEGIN:VCALENDAR',
      'VERSION:2.0',
      'PRODID:-//Luminovia//Test//DE',
      'BEGIN:VEVENT',
      'UID:dst-test-1',
      'SUMMARY:Herbst-Termin',
      'DTSTART;TZID=Europe/Berlin:20261024T023000',
      'DTEND;TZID=Europe/Berlin:20261024T033000',
      'RRULE:FREQ=DAILY;COUNT=3',
      'END:VEVENT',
      'END:VCALENDAR',
    ].join('\r\n')
    const events = parseCalendarImport(ics, 'Europe/Berlin', '2026-10-24', '2026-10-26', 'Ohne Titel')
    expect(events.map((e) => e.starts_at)).toEqual([
      '2026-10-24T00:30:00.000Z',
      '2026-10-25T00:30:00.000Z', // earlier fold occurrence (+02:00)
      '2026-10-26T01:30:00.000Z', // CET (+01:00)
    ])
  })
})
