import { describe, expect, it } from 'vitest'
import { parseCalendarImportJsonPayload } from '../shared/calendar/import-ical'
import { calendarImportJson } from '../shared/calendar/schema'

const validEvent = {
  uid: 'evt-1',
  title: 'Planung',
  description: 'Wochenstart',
  starts_at: '2026-03-29T01:00:00+01:00',
  ends_at: '2026-03-29T03:30:00+02:00',
  time_zone: 'Europe/Berlin',
}

describe('parseCalendarImportJsonPayload parity with calendarImportJson', () => {
  it('accepts valid payloads and matches Zod', () => {
    const payload = {
      p_events: [
        validEvent,
        { ...validEvent, uid: 'evt-2', starts_at: '2026-03-30T09:00:00Z', ends_at: '2026-03-30T10:00:00Z' },
      ],
    }
    const source = JSON.stringify(payload)
    expect(calendarImportJson.safeParse(payload).success).toBe(true)
    expect(parseCalendarImportJsonPayload(source)).toEqual(payload)
  })

  const invalidCases: Array<[string, unknown]> = [
    ['malformed root', []],
    ['extra root key', { p_events: [validEvent], extra: true }],
    ['empty array', { p_events: [] }],
    [
      'too many items',
      { p_events: Array.from({ length: 501 }, (_, i) => ({ ...validEvent, uid: `u-${i}` })) },
    ],
    ['duplicate uid', { p_events: [validEvent, validEvent] }],
    ['extra event key', { p_events: [{ ...validEvent, extra: 1 }] }],
    [
      'missing event key',
      {
        p_events: [
          {
            uid: 'x',
            title: 't',
            description: '',
            starts_at: validEvent.starts_at,
            ends_at: validEvent.ends_at,
          },
        ],
      },
    ],
    ['empty uid', { p_events: [{ ...validEvent, uid: '' }] }],
    ['null byte in uid', { p_events: [{ ...validEvent, uid: 'a\0b' }] }],
    ['blank title', { p_events: [{ ...validEvent, title: '   ' }] }],
    ['overlong title', { p_events: [{ ...validEvent, title: 'a'.repeat(201) }] }],
    ['null byte in description', { p_events: [{ ...validEvent, description: 'ok\0no' }] }],
    ['missing offset', { p_events: [{ ...validEvent, starts_at: '2026-03-29T01:00:00' }] }],
    ['invalid calendar date', { p_events: [{ ...validEvent, starts_at: '2026-02-30T01:00:00Z' }] }],
    ['end not after start', { p_events: [{ ...validEvent, ends_at: validEvent.starts_at }] }],
    ['invalid timezone', { p_events: [{ ...validEvent, time_zone: 'Mars/Olympus' }] }],
    ['fixed offset timezone', { p_events: [{ ...validEvent, time_zone: '+02:00' }] }],
  ]

  for (const [label, payload] of invalidCases) {
    it(`rejects ${label}`, () => {
      expect(calendarImportJson.safeParse(payload).success).toBe(false)
      expect(parseCalendarImportJsonPayload(JSON.stringify(payload))).toBeNull()
    })
  }

  it('rejects invalid JSON text', () => {
    expect(parseCalendarImportJsonPayload('{not json')).toBeNull()
  })
})
