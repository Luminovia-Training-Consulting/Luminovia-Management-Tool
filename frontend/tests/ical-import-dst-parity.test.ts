import { describe, expect, it } from 'vitest'
import { firstLocalInstant, zonedInstant } from '../shared/courses/dates'
import {
  addCalendarDays,
  diffCalendarDays,
  formatUtcIso,
  parseIsoOffsetEpochMs,
  startOfLocalDayEpochMs,
  zonedWallClockToFirstEpochMs,
} from '../shared/courses/instants'
import { parseCalendarImport } from '../shared/calendar/import-ical'

describe('IANA DST helpers', () => {
  const zones = ['UTC', 'Europe/Berlin', 'America/New_York', 'Asia/Tokyo', 'Australia/Lord_Howe'] as const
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
  ] as const

  const expectedUtc: Record<(typeof zones)[number], readonly string[]> = {
    UTC: [
      '2026-01-15T09:30:00.000Z',
      '2026-03-08T02:30:00.000Z',
      '2026-03-29T02:30:00.000Z',
      '2026-04-05T01:30:00.000Z',
      '2026-07-01T23:59:59.000Z',
      '2026-10-04T02:15:00.000Z',
      '2026-10-25T02:30:00.000Z',
      '2026-11-01T01:30:00.000Z',
      '2024-02-29T00:00:00.000Z',
    ],
    'Europe/Berlin': [
      '2026-01-15T08:30:00.000Z',
      '2026-03-08T01:30:00.000Z',
      '2026-03-29T01:30:00.000Z',
      '2026-04-04T23:30:00.000Z',
      '2026-07-01T21:59:59.000Z',
      '2026-10-04T00:15:00.000Z',
      '2026-10-25T00:30:00.000Z',
      '2026-11-01T00:30:00.000Z',
      '2024-02-28T23:00:00.000Z',
    ],
    'America/New_York': [
      '2026-01-15T14:30:00.000Z',
      '2026-03-08T07:30:00.000Z',
      '2026-03-29T06:30:00.000Z',
      '2026-04-05T05:30:00.000Z',
      '2026-07-02T03:59:59.000Z',
      '2026-10-04T06:15:00.000Z',
      '2026-10-25T06:30:00.000Z',
      '2026-11-01T05:30:00.000Z',
      '2024-02-29T05:00:00.000Z',
    ],
    'Asia/Tokyo': [
      '2026-01-15T00:30:00.000Z',
      '2026-03-07T17:30:00.000Z',
      '2026-03-28T17:30:00.000Z',
      '2026-04-04T16:30:00.000Z',
      '2026-07-01T14:59:59.000Z',
      '2026-10-03T17:15:00.000Z',
      '2026-10-24T17:30:00.000Z',
      '2026-10-31T16:30:00.000Z',
      '2024-02-28T15:00:00.000Z',
    ],
    'Australia/Lord_Howe': [
      '2026-01-14T22:30:00.000Z',
      '2026-03-07T15:30:00.000Z',
      '2026-03-28T15:30:00.000Z',
      '2026-04-04T14:30:00.000Z',
      '2026-07-01T13:29:59.000Z',
      '2026-10-03T15:45:00.000Z',
      '2026-10-24T15:30:00.000Z',
      '2026-10-31T14:30:00.000Z',
      '2024-02-28T13:00:00.000Z',
    ],
  }

  for (const zone of zones) {
    cases.forEach((parts, index) => {
      it(`resolves ${zone} ${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute} to exact UTC`, () => {
        const expected = expectedUtc[zone][index]!
        const actualMs = zonedWallClockToFirstEpochMs(parts, zone)
        expect(actualMs).not.toBeNull()
        expect(formatUtcIso(actualMs!)).toBe(expected)
        expect(firstLocalInstant(parts, zone)?.toISOString()).toBe(expected)
      })
    })
  }

  it('rejects invalid calendar dates, non-IANA zones, DST gaps, and ambiguous folds', () => {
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
    expect(
      firstLocalInstant({ year: 2026, month: 2, day: 29, hour: 9, minute: 0, second: 0 }, 'UTC'),
    ).toBeNull()

    // zonedInstant must reject gaps and folds while accepting boundary minutes.
    expect(zonedInstant('2026-03-08T02:30', 'America/New_York')).toBeNull()
    expect(zonedInstant('2026-11-01T01:30', 'America/New_York')).toBeNull()
    expect(zonedInstant('2026-03-29T02:30', 'Europe/Berlin')).toBeNull()
    expect(zonedInstant('2026-10-25T02:30', 'Europe/Berlin')).toBeNull()
    expect(zonedInstant('2026-10-04T02:15', 'Australia/Lord_Howe')).toBeNull()
    expect(zonedInstant('2026-04-05T01:45', 'Australia/Lord_Howe')).toBeNull()
    expect(zonedInstant('2026-03-29T01:59', 'Europe/Berlin')).toBe('2026-03-29T00:59:00.000Z')
    expect(zonedInstant('2026-03-29T03:00', 'Europe/Berlin')).toBe('2026-03-29T01:00:00.000Z')
    expect(zonedInstant('2026-04-05T01:29', 'Australia/Lord_Howe')).toBe('2026-04-04T14:29:00.000Z')
    expect(zonedInstant('2026-04-05T02:00', 'Australia/Lord_Howe')).toBe('2026-04-04T15:30:00.000Z')
  })

  it('parses strict ISO offset instants and civil day arithmetic', () => {
    expect(parseIsoOffsetEpochMs('2026-03-29T04:00:00+02:00')).toBe(Date.parse('2026-03-29T02:00:00.000Z'))
    expect(parseIsoOffsetEpochMs('2026-02-30T10:00:00Z')).toBeNull()
    expect(parseIsoOffsetEpochMs('2026-03-29T04:00:00')).toBeNull()
    expect(addCalendarDays('2024-02-28', 1)).toBe('2024-02-29')
    expect(addCalendarDays('2026-12-31', 1)).toBe('2027-01-01')
    expect(diffCalendarDays('2026-01-01', '2026-01-10')).toBe(9)
    expect(formatUtcIso(startOfLocalDayEpochMs('2026-10-25', 'Europe/Berlin')!)).toBe(
      '2026-10-24T22:00:00.000Z',
    )
    expect(formatUtcIso(startOfLocalDayEpochMs('2026-03-29', 'Europe/Berlin')!)).toBe(
      '2026-03-28T23:00:00.000Z',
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
