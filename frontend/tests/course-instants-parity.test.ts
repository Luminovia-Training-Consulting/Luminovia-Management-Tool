import { describe, expect, it } from 'vitest'
import { validZone } from '../shared/courses/instants'
import { countTeachingDays } from '../shared/courses/scheduled-rate'

describe('instants.ts and scheduled-rate.ts IANA zone and DST invariants', () => {
  const zoneExpectations: ReadonlyArray<readonly [string, boolean]> = [
    ['UTC', true],
    ['Etc/UTC', true],
    ['Europe/Berlin', true],
    ['America/New_York', true],
    ['America/Los_Angeles', true],
    ['Asia/Tokyo', true],
    ['Australia/Sydney', true],
    ['Australia/Lord_Howe', true],
    ['Pacific/Auckland', true],
    ['Etc/GMT+2', true],
    ['', false],
    ['Invalid/Zone', false],
    ['+02:00', false],
    ['-05:00', false],
    ['UTC+2', false],
    ['UTC+00:00', false],
    ['GMT-4', false],
    ['GMT+02:00', false],
  ]

  it('validZone accepts standard IANA zones and rejects invalid names and fixed offsets', () => {
    for (const [zone, expected] of zoneExpectations) {
      expect(validZone(zone), `zone=${zone}`).toBe(expected)
    }
  })

  it('countTeachingDays handles DST transitions accurately and retains PostgreSQL microseconds', () => {
    const cases: Array<{
      zone: string
      expected: number
      sessions: Array<{ starts_at: string; ends_at: string }>
    }> = [
      {
        zone: 'Europe/Berlin',
        expected: 2,
        sessions: [
          // 2026-03-28 23:00 CET -> 2026-03-29 00:00 CET (exclusive)
          { starts_at: '2026-03-28T22:00:00Z', ends_at: '2026-03-28T23:00:00Z' },
          // 2026-03-29 01:00 CET -> 2026-03-29 04:00 CEST
          { starts_at: '2026-03-29T00:00:00Z', ends_at: '2026-03-29T02:00:00Z' },
        ],
      },
      {
        zone: 'America/New_York',
        expected: 2,
        sessions: [
          // 2026-10-31 23:00 EDT -> 2026-11-01 03:00 EST
          { starts_at: '2026-11-01T03:00:00Z', ends_at: '2026-11-01T08:00:00Z' },
          // 2026-11-01 04:00 EST -> 2026-11-01 23:59:59 EST
          { starts_at: '2026-11-01T09:00:00Z', ends_at: '2026-11-02T04:59:59Z' },
        ],
      },
      {
        zone: 'Australia/Lord_Howe',
        expected: 1,
        sessions: [
          // 2026-10-04 01:30 LHST -> 2026-10-04 23:00 LHDT (30m spring-forward)
          { starts_at: '2026-10-03T15:00:00Z', ends_at: '2026-10-04T12:00:00Z' },
        ],
      },
      {
        zone: 'Australia/Lord_Howe',
        expected: 1,
        sessions: [
          // 2026-04-05 00:00 LHDT -> 2026-04-06 00:00 LHST (exclusive, 30m autumn fold)
          { starts_at: '2026-04-04T13:00:00Z', ends_at: '2026-04-05T13:30:00Z' },
        ],
      },
      {
        zone: 'Australia/Lord_Howe',
        expected: 2,
        sessions: [
          // Crosses 2026-04-06 00:00 LHST by 1ms
          { starts_at: '2026-04-04T13:00:00Z', ends_at: '2026-04-05T13:30:00.001Z' },
        ],
      },
    ]
    for (const c of cases) {
      expect(countTeachingDays(c.sessions, c.zone), c.zone).toBe(c.expected)
    }
    // Microsecond-precision session crossing into June 2 counts as 2 days.
    expect(
      countTeachingDays(
        [
          { starts_at: '2026-06-01T00:00:00Z', ends_at: '2026-06-02T00:00:00Z' },
          { starts_at: '2026-06-02T00:00:00Z', ends_at: '2026-06-02T00:00:00.000100Z' },
        ],
        'UTC',
      ),
    ).toBe(2)
    expect(
      countTeachingDays([{ starts_at: '2026-06-01T10:00:00Z', ends_at: '2026-06-01T10:00:00Z' }], 'UTC'),
    ).toBeNull()
    expect(
      countTeachingDays([{ starts_at: '2026-06-01T10:00:00Z', ends_at: '2026-06-01T12:00:00Z' }], 'Bad/Zone'),
    ).toBeNull()
  })
})
