import { DateTime, IANAZone } from 'luxon'
import { describe, expect, it } from 'vitest'
import { validZone } from '../shared/courses/instants'
import { countTeachingDays } from '../shared/courses/scheduled-rate'

function luxonCountTeachingDays(
  sessions: readonly { starts_at: string; ends_at: string }[],
  zone: string,
): number | null {
  const days = new Set<number>()
  for (const session of sessions) {
    const start = DateTime.fromISO(session.starts_at, { setZone: true }).setZone(zone)
    const endRaw = DateTime.fromISO(session.ends_at, { setZone: true }).setZone(zone)
    if (!start.isValid || !endRaw.isValid || endRaw <= start) return null
    const last = endRaw.minus({ milliseconds: 1 })
    let cur = start.setZone('UTC', { keepLocalTime: true }).startOf('day').toMillis() / 86_400_000
    const finish = last.setZone('UTC', { keepLocalTime: true }).startOf('day').toMillis() / 86_400_000
    while (cur <= finish) {
      days.add(cur)
      cur += 1
    }
  }
  return days.size
}

describe('instants.ts and scheduled-rate.ts Luxon parity', () => {
  const zones = [
    'UTC',
    'Europe/Berlin',
    'America/New_York',
    'Asia/Tokyo',
    'Australia/Lord_Howe',
    'Pacific/Auckland',
    '',
    'Invalid/Zone',
    '+02:00',
    '-05:00',
    'UTC+2',
    'GMT-4',
    'Etc/GMT+2',
  ]

  it('validZone matches Luxon IANAZone.isValidZone for standard and invalid zones and rejects fixed offsets', () => {
    const fixedOffsets = new Set(['+02:00', '-05:00', 'UTC+2', 'GMT-4'])
    for (const zone of zones) {
      if (fixedOffsets.has(zone)) {
        expect(validZone(zone), `zone=${zone}`).toBe(false)
      } else {
        expect(validZone(zone), `zone=${zone}`).toBe(IANAZone.isValidZone(zone))
      }
    }
  })

  it('countTeachingDays matches Luxon across DST transitions and retains PostgreSQL microseconds', () => {
    const cases: Array<{ zone: string; sessions: Array<{ starts_at: string; ends_at: string }> }> = [
      {
        zone: 'Europe/Berlin',
        sessions: [
          { starts_at: '2026-03-28T22:00:00Z', ends_at: '2026-03-28T23:00:00Z' },
          { starts_at: '2026-03-29T00:00:00Z', ends_at: '2026-03-29T02:00:00Z' },
        ],
      },
      {
        zone: 'America/New_York',
        sessions: [
          { starts_at: '2026-11-01T03:00:00Z', ends_at: '2026-11-01T08:00:00Z' },
          { starts_at: '2026-11-01T09:00:00Z', ends_at: '2026-11-02T04:59:59Z' },
        ],
      },
      {
        zone: 'Australia/Lord_Howe',
        sessions: [{ starts_at: '2026-10-03T15:00:00Z', ends_at: '2026-10-04T12:00:00Z' }],
      },
    ]
    for (const c of cases) {
      expect(countTeachingDays(c.sessions, c.zone), c.zone).toBe(luxonCountTeachingDays(c.sessions, c.zone))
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
