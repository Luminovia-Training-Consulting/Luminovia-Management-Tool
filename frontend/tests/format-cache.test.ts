import { describe, expect, it } from 'vitest'
import {
  deCollator,
  formatBytesDe,
  formatCurrencyDe,
  formatDateDe,
  formatDateTimeDe,
  getCollator,
  getDateTimeFormatter,
  getNumberFormatter,
} from '~/lib/format-cache'
import { fileSize } from '~/lib/files'
import { formatBytes as formatSystemBytes } from '~/lib/platform-system'
import { sortCourses, type CourseEntry } from '~/lib/course-library'

describe('format-cache', () => {
  it('reuses singleton formatter instances for identical locale and options', () => {
    const dtA = getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' })
    const dtB = getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' })
    expect(dtA).toBe(dtB)

    const numA = getNumberFormatter('de-DE', { style: 'currency', currency: 'EUR' })
    const numB = getNumberFormatter('de-DE', { style: 'currency', currency: 'EUR' })
    expect(numA).toBe(numB)

    const colA = getCollator('de', { sensitivity: 'base' })
    const colB = getCollator('de', { sensitivity: 'base' })
    expect(colA).toBe(colB)

    expect(getCollator('de')).toBe(deCollator)
  })

  it('produces deterministic cache keys regardless of option insertion order or undefined fields', () => {
    const dtA = getDateTimeFormatter('de-DE', {
      timeZone: 'Europe/Berlin',
      dateStyle: 'medium',
      timeStyle: 'short',
    })
    const dtB = getDateTimeFormatter('de-DE', {
      timeStyle: 'short',
      dateStyle: 'medium',
      timeZone: 'Europe/Berlin',
      weekday: undefined,
    })
    expect(dtA).toBe(dtB)

    const numA = getNumberFormatter('de-DE', {
      currency: 'USD',
      style: 'currency',
      minimumFractionDigits: undefined,
    })
    const numB = getNumberFormatter('de-DE', { style: 'currency', currency: 'USD' })
    expect(numA).toBe(numB)

    const colA = getCollator('de-DE', { numeric: true, sensitivity: 'accent' })
    const colB = getCollator('de-DE', { sensitivity: 'accent', numeric: true, usage: undefined })
    expect(colA).toBe(colB)
  })

  it('matches native German currency, date, date-time, and byte formatting', () => {
    const instant = '2026-06-15T12:30:00Z'

    expect(formatCurrencyDe(1234.5, 'EUR')).toBe(
      new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR' }).format(1234.5),
    )
    expect(formatCurrencyDe(99, 'CHF')).toBe(
      new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'CHF' }).format(99),
    )

    expect(formatDateDe(instant, 'UTC')).toBe(
      new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeZone: 'UTC' }).format(new Date(instant)),
    )
    expect(formatDateDe(Date.parse(instant))).toBe(
      new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium' }).format(new Date(instant)),
    )
    expect(formatDateDe(new Date(instant), 'Europe/Berlin')).toBe(
      new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeZone: 'Europe/Berlin' }).format(
        new Date(instant),
      ),
    )

    expect(formatDateTimeDe(instant, 'Europe/Berlin')).toBe(
      new Intl.DateTimeFormat('de-DE', {
        dateStyle: 'medium',
        timeStyle: 'short',
        timeZone: 'Europe/Berlin',
      }).format(new Date(instant)),
    )
    expect(formatDateTimeDe(Date.parse(instant))).toBe(
      new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(instant)),
    )

    expect(formatBytesDe(0)).toBe('0 B')
    expect(formatBytesDe(-10)).toBe('0 B')
    expect(formatBytesDe(Number.NaN)).toBe('0 B')
    expect(formatBytesDe(512)).toBe('512 B')
    expect(formatBytesDe(1536)).toBe(formatSystemBytes(1536))
    expect(formatBytesDe(1536)).toBe('1,5 KiB')
    expect(formatBytesDe(2 * 1024 * 1024)).toBe('2 MiB')
    expect(formatBytesDe(3.5 * 1024 * 1024 * 1024)).toBe('3,5 GiB')
    expect(fileSize(1536)).toBe(
      new Intl.NumberFormat('de', { maximumFractionDigits: 1 }).format(1536 / 1024) + ' KiB',
    )
    expect(fileSize(2 * 1024 * 1024)).toBe(
      new Intl.NumberFormat('de', { maximumFractionDigits: 1 }).format(2048) + ' KiB',
    )
  })

  it('evicts oldest entries once cache exceeds 64 distinct keys (LRU)', () => {
    // Seed 64 distinct number formatters.
    const first = getNumberFormatter('de-DE', {
      useGrouping: false,
      minimumFractionDigits: 0,
      maximumFractionDigits: 0,
      notation: 'standard',
      currencyDisplay: 'symbol',
    })
    const second = getNumberFormatter('de-DE', {
      useGrouping: true,
      minimumFractionDigits: 0,
      maximumFractionDigits: 0,
      notation: 'standard',
      currencyDisplay: 'symbol',
    })
    expect(first).not.toBe(second)

    // Keep `first` warm by accessing it again, then add 63 more unique entries (total 65 distinct keys).
    expect(
      getNumberFormatter('de-DE', {
        useGrouping: false,
        minimumFractionDigits: 0,
        maximumFractionDigits: 0,
        notation: 'standard',
        currencyDisplay: 'symbol',
      }),
    ).toBe(first)

    for (let i = 0; i < 63; i++) {
      getNumberFormatter('de-DE', {
        minimumIntegerDigits: (i % 21) + 1,
        maximumFractionDigits: Math.floor(i / 21),
      })
    }

    // `first` stayed within the 64 most-recently-used entries; `second` was evicted.
    expect(
      getNumberFormatter('de-DE', {
        useGrouping: false,
        minimumFractionDigits: 0,
        maximumFractionDigits: 0,
        notation: 'standard',
        currencyDisplay: 'symbol',
      }),
    ).toBe(first)
    expect(
      getNumberFormatter('de-DE', {
        useGrouping: true,
        minimumFractionDigits: 0,
        maximumFractionDigits: 0,
        notation: 'standard',
        currencyDisplay: 'symbol',
      }),
    ).not.toBe(second)

    // Exercise eviction on date-time and collator caches too.
    const weekdays = ['short', 'long', 'narrow'] as const
    const months = ['numeric', '2-digit', 'short', 'long', 'narrow'] as const
    const days = ['numeric', '2-digit'] as const
    const hours = ['numeric', '2-digit'] as const
    const minutes = ['numeric', '2-digit'] as const
    const dtOptions: Intl.DateTimeFormatOptions[] = []
    for (const weekday of weekdays)
      for (const month of months)
        for (const day of days)
          for (const hour of hours)
            for (const minute of minutes) dtOptions.push({ weekday, month, day, hour, minute })

    const firstDt = getDateTimeFormatter('de-DE', dtOptions[0]!)
    for (let i = 1; i <= 64; i++) {
      getDateTimeFormatter('de-DE', dtOptions[i]!)
    }
    expect(getDateTimeFormatter('de-DE', dtOptions[0]!)).not.toBe(firstDt)

    const sensitivities = ['base', 'accent', 'case', 'variant'] as const
    const caseFirsts = ['upper', 'lower', 'false'] as const
    const usages = ['sort', 'search'] as const
    const colOptions: Intl.CollatorOptions[] = []
    for (const sensitivity of sensitivities)
      for (const caseFirst of caseFirsts)
        for (const usage of usages)
          for (const numeric of [false, true])
            for (const ignorePunctuation of [false, true])
              colOptions.push({ sensitivity, caseFirst, usage, numeric, ignorePunctuation })

    const firstCol = getCollator('de-DE', colOptions[0]!)
    for (let i = 1; i <= 64; i++) {
      getCollator('de-DE', colOptions[i]!)
    }
    expect(getCollator('de-DE', colOptions[0]!)).not.toBe(firstCol)
  })

  it('sorts courses immutably using German collation with ascending date tie-breaking', () => {
    const makeEntry = (
      id: string,
      title: string,
      company: string | null,
      published: boolean,
      archivedAt: string | null = null,
    ) =>
      ({
        title,
        search: '',
        lecturers: [],
        row: {
          id,
          published,
          archived_at: archivedAt,
          organisations: company === null ? null : { name: company },
        },
      }) as unknown as CourseEntry

    const entries = [
      makeEntry('1', 'Öffentlichkeitsarbeit', 'Zeta GmbH', true),
      makeEntry('2', 'Agile Führung', null, false),
      makeEntry('3', 'Büromanagement', 'Alpha AG', false, '2026-01-01T00:00:00Z'),
    ]

    const byDate = sortCourses(entries, 'date')
    expect(byDate).not.toBe(entries)
    expect(byDate.map((entry) => entry.row.id)).toEqual(['2', '3', '1'])

    expect(sortCourses(entries, 'title').map((entry) => entry.row.id)).toEqual(['2', '3', '1'])
    expect(sortCourses(entries, 'company').map((entry) => entry.row.id)).toEqual(['2', '3', '1'])
    expect(sortCourses(entries, 'status').map((entry) => entry.row.id)).toEqual(['3', '2', '1'])
    expect(entries.map((entry) => entry.row.id)).toEqual(['1', '2', '3'])
  })
})
