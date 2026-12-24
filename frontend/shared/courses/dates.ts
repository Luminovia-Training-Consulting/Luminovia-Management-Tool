/**
 * Shared IANA local-time conversion and localized instant/money display. Reject
 * nonexistent/ambiguous DST input for new bookings; never perform implicit currency conversion.
 */
import {
  compareScheduleInstants,
  parseIsoOffsetEpochMs,
  validZone,
  zonedWallClockToFirstEpochMs,
  type SessionWindow,
  type WallClockParts,
} from './instants.ts'

export {
  compareInstantPoints,
  compareScheduleInstants,
  parseInstantPoint,
  validScheduleIntervals,
  type SessionWindow,
  type WallClockParts,
} from './instants.ts'

const localDatePattern = /^(\d{4})-(\d{2})-(\d{2})$/
const localMinutePattern = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/
const localDateTimePattern = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,9}))?)?$/

function utcDate(year: number, month: number, day: number, hour = 0, minute = 0, second = 0): Date {
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  date.setUTCHours(hour, minute, second, 0)
  return date
}

const wallClockFormatters = new Map<string, Intl.DateTimeFormat>()
const maxWallClockFormatters = 32

function wallClockFormatter(zone: string): Intl.DateTimeFormat | null {
  let formatter = wallClockFormatters.get(zone)
  if (!formatter) {
    try {
      formatter = new Intl.DateTimeFormat('en-US', {
        timeZone: zone,
        calendar: 'iso8601',
        hourCycle: 'h23',
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        second: '2-digit',
      })
    } catch (error) {
      if (!(error instanceof RangeError)) throw error
      return null
    }
    if (wallClockFormatters.size >= maxWallClockFormatters) {
      wallClockFormatters.delete(wallClockFormatters.keys().next().value!)
    }
    wallClockFormatters.set(zone, formatter)
  }
  return formatter
}

function zonedWallClock(epochMs: number, zone: string): WallClockParts | null {
  const formatter = wallClockFormatter(zone)
  if (!formatter) return null
  let year = 0
  let month = 0
  let day = 0
  let hour = 0
  let minute = 0
  let second = 0
  for (const part of formatter.formatToParts(epochMs)) {
    switch (part.type) {
      case 'year':
        year = Number(part.value)
        break
      case 'month':
        month = Number(part.value)
        break
      case 'day':
        day = Number(part.value)
        break
      case 'hour':
        hour = Number(part.value)
        break
      case 'minute':
        minute = Number(part.value)
        break
      case 'second':
        second = Number(part.value)
        break
    }
  }
  return { year, month, day, hour: hour === 24 ? 0 : hour, minute, second }
}

function zonedAsUtcMs(epochMs: number, zone: string): number | null {
  const parts = zonedWallClock(epochMs, zone)
  if (!parts) return null
  return utcDate(parts.year, parts.month, parts.day, parts.hour, parts.minute, parts.second).getTime()
}

function zoneOffsetMs(epochMs: number, zone: string): number | null {
  const localMs = zonedAsUtcMs(epochMs, zone)
  if (localMs === null) return null
  return localMs - Math.floor(epochMs / 1000) * 1000
}

function formatLocalMinuteInZone(epochMs: number, zone: string): string | null {
  const parts = zonedWallClock(epochMs, zone)
  if (!parts) return null
  const y = String(parts.year).padStart(4, '0')
  const m = String(parts.month).padStart(2, '0')
  const d = String(parts.day).padStart(2, '0')
  const hh = String(parts.hour).padStart(2, '0')
  const mm = String(parts.minute).padStart(2, '0')
  return `${y}-${m}-${d}T${hh}:${mm}`
}

/** Choose the earlier occurrence of a repeated civil time for calendar boundaries. */
export function firstLocalInstant(parts: WallClockParts, zone: string): Date | null {
  const ms = zonedWallClockToFirstEpochMs(parts, zone)
  return ms === null ? null : new Date(ms)
}

/** Convert only existing, unambiguous local minute values to UTC; return null for DST gaps/duplicates. */
export function zonedInstant(value: string, zone: string): string | null {
  if (!validZone(zone)) return null
  const match = localMinutePattern.exec(value)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const hour = Number(match[4])
  const minute = Number(match[5])
  if (month < 1 || month > 12 || day < 1 || hour > 23 || minute > 59) return null
  const parsed = utcDate(year, month, day, hour, minute, 0)
  if (
    parsed.getUTCFullYear() !== year ||
    parsed.getUTCMonth() !== month - 1 ||
    parsed.getUTCDate() !== day ||
    parsed.getUTCHours() !== hour ||
    parsed.getUTCMinutes() !== minute
  )
    return null
  const targetUtc = parsed.getTime()
  if (zone === 'UTC' || zone === 'Etc/UTC') return parsed.toISOString()

  const probeSpan = 36 * 3_600_000
  const halfSpan = 18 * 3_600_000
  const offsets = new Set<number>()
  for (const delta of [-probeSpan, -halfSpan, 0, halfSpan, probeSpan]) {
    const offset = zoneOffsetMs(targetUtc + delta, zone)
    if (offset !== null) offsets.add(offset)
  }
  const matches = new Set<number>()
  for (const offset of offsets) {
    const candidate = targetUtc - offset
    if (zonedAsUtcMs(candidate, zone) === targetUtc) matches.add(candidate)
  }
  // Reject both nonexistent DST spring-forward gaps (0 matches) and ambiguous autumn folds (2+ matches).
  if (matches.size !== 1) return null
  return new Date(matches.values().next().value!).toISOString()
}

/** Preserve an exact reviewed instant only while its wall-time editor is unchanged; new edits still reject DST gaps and duplicates. */
export function zonedInstantForEdit(
  value: string,
  zone: string,
  originalValue: string,
  originalInstant: string | null,
): string | null {
  if (value === originalValue) return originalInstant
  return value ? zonedInstant(value, zone) : null
}

/** A minute editor cannot reconstruct stored seconds or pick an offset in a DST fold. Keep the exact instant while the same zone and displayed minute are retained. */
export function zonedInstantForScheduleEdit(
  value: string,
  zone: string,
  originalInstant?: string,
  originalZone?: string,
): string | null {
  if (originalInstant && originalZone === zone && validZone(zone)) {
    const originalMs = parseIsoOffsetEpochMs(originalInstant)
    if (originalMs !== null && formatLocalMinuteInZone(originalMs, zone) === value) return originalInstant
  }
  return zonedInstant(value, zone)
}

type ScheduleWindow = SessionWindow & { time_zone: string }

/** Resolve the two endpoints of a published window and require a positive duration. */
export function resolveScheduleWindow(value: ScheduleWindow, original?: ScheduleWindow) {
  const starts_at = zonedInstantForScheduleEdit(
    value.starts_at,
    value.time_zone,
    original?.starts_at,
    original?.time_zone,
  )
  const ends_at = zonedInstantForScheduleEdit(
    value.ends_at,
    value.time_zone,
    original?.ends_at,
    original?.time_zone,
  )
  if (!starts_at || !ends_at) return null
  // Both endpoints were produced by the validated zoned-time conversion above.
  return compareScheduleInstants(starts_at, ends_at)! < 0 ? { starts_at, ends_at } : null
}

// Reuse ICU formatters in large lists while bounding the number of retained zones.
const dateTimeFormatters = new Map<string, Intl.DateTimeFormat>()
const maxDateTimeFormatters = 32

function dateTimeFormatter(language: string, zone: string, dateStyle: 'medium' | 'short') {
  const key = JSON.stringify([language, zone, dateStyle])
  let formatter = dateTimeFormatters.get(key)
  if (!formatter) {
    try {
      formatter = new Intl.DateTimeFormat(language, {
        dateStyle,
        timeStyle: 'short',
        timeZone: zone,
      })
    } catch (error) {
      if (!(error instanceof RangeError)) throw error
      return null
    }
    if (dateTimeFormatters.size >= maxDateTimeFormatters)
      dateTimeFormatters.delete(dateTimeFormatters.keys().next().value!)
    dateTimeFormatters.set(key, formatter)
  }
  return formatter
}

const maxDateTimeInstant = 8_640_000_000_000_000

/** Format a valid instant, or let semantic time elements omit unconfirmed data. */
export function dateTimeOrNull(
  value: string | number,
  language: string,
  zone: string,
  dateStyle: 'medium' | 'short' = 'medium',
) {
  const instant = typeof value === 'number' ? value : Date.parse(value)
  return Math.abs(instant) <= maxDateTimeInstant
    ? (dateTimeFormatter(language, zone, dateStyle)?.format(instant) ?? null)
    : null
}

/** Format an instant in the requested language and explicit display zone. */
export function dateTime(
  iso: string,
  language: string,
  zone: string,
  dateStyle: 'medium' | 'short' = 'medium',
) {
  return dateTimeOrNull(iso, language, zone, dateStyle) ?? '–'
}

/** Format an ordered range; imports with unreadable timestamps render a placeholder. */
export function dateTimeRange(start: string, end: string, language: string, zone: string) {
  const from = Date.parse(start)
  const to = Date.parse(end)
  return Number.isFinite(from) && Number.isFinite(to) && from <= to
    ? (dateTimeFormatter(language, zone, 'medium')?.formatRange(from, to) ?? '–')
    : '–'
}

const moneyFormatters = new Map<string, Intl.NumberFormat>()
const maxMoneyFormatters = 32

/** Format the supplied amount in its original currency without exchange-rate conversion. */
export function money(amount: number, currency: string, language: string) {
  if (!Number.isFinite(amount)) return '–'
  const key = JSON.stringify([language, currency])
  let formatter = moneyFormatters.get(key)
  if (!formatter) {
    try {
      formatter = new Intl.NumberFormat(language, {
        style: 'currency',
        currency,
      })
    } catch (error) {
      if (!(error instanceof RangeError)) throw error
      return '–'
    }
    if (moneyFormatters.size >= maxMoneyFormatters)
      moneyFormatters.delete(moneyFormatters.keys().next().value!)
    moneyFormatters.set(key, formatter)
  }
  return formatter.format(amount)
}

export { validZone } from './instants.ts'

const utcDateFormatters = new Map<string, Intl.DateTimeFormat>()
const maxUtcDateFormatters = 32

function parseUtcDateDisplayMs(value: string): number | null {
  const dateMatch = localDatePattern.exec(value)
  if (dateMatch) {
    const year = Number(dateMatch[1])
    const month = Number(dateMatch[2])
    const day = Number(dateMatch[3])
    if (month < 1 || month > 12 || day < 1) return null
    const parsed = utcDate(year, month, day)
    if (parsed.getUTCFullYear() !== year || parsed.getUTCMonth() !== month - 1 || parsed.getUTCDate() !== day)
      return null
    return parsed.getTime()
  }
  const offsetMs = parseIsoOffsetEpochMs(value)
  if (offsetMs !== null) return offsetMs
  const localMatch = localDateTimePattern.exec(value)
  if (localMatch) {
    const year = Number(localMatch[1])
    const month = Number(localMatch[2])
    const day = Number(localMatch[3])
    const hour = Number(localMatch[4])
    const minute = Number(localMatch[5])
    const second = localMatch[6] ? Number(localMatch[6]) : 0
    const fracMs = localMatch[7] ? Number(localMatch[7].slice(0, 3).padEnd(3, '0')) : 0
    if (month < 1 || month > 12 || day < 1 || hour > 23 || minute > 59 || second > 59) return null
    const parsed = utcDate(year, month, day, hour, minute, second)
    if (
      parsed.getUTCFullYear() !== year ||
      parsed.getUTCMonth() !== month - 1 ||
      parsed.getUTCDate() !== day ||
      parsed.getUTCHours() !== hour ||
      parsed.getUTCMinutes() !== minute ||
      parsed.getUTCSeconds() !== second
    )
      return null
    return parsed.getTime() + fracMs
  }
  return null
}

/** Display a finance date or timestamp as a calendar date in UTC. */
export function formatUtcDate(value: string, language: string) {
  const instant = parseUtcDateDisplayMs(value)
  if (instant === null || Math.abs(instant) > maxDateTimeInstant) return '–'
  let formatter = utcDateFormatters.get(language)
  if (!formatter) {
    try {
      formatter = new Intl.DateTimeFormat(language, {
        year: 'numeric',
        month: 'short',
        day: 'numeric',
        timeZone: 'UTC',
      })
    } catch (error) {
      if (!(error instanceof RangeError)) throw error
      return '–'
    }
    if (utcDateFormatters.size >= maxUtcDateFormatters) {
      utcDateFormatters.delete(utcDateFormatters.keys().next().value!)
    }
    utcDateFormatters.set(language, formatter)
  }
  return formatter.format(instant)
}
