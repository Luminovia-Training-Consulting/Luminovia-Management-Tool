/** Zero-dependency IANA zone validation and microsecond-precision instant comparisons. */

export type SessionWindow = { starts_at: string; ends_at: string }

// Date.parse retains milliseconds. Keep the next three digits separately so
// the full PostgreSQL precision never has to fit in one JavaScript number.
function subMillisecondMicroseconds(instant: string): number {
  const digits = /\.\d{3}(\d{1,3})\d*(?:Z|[+-]\d{2}:?\d{2})$/i.exec(instant)?.[1]
  return digits ? Number(digits.padEnd(3, '0')) : 0
}

/** Compare absolute instants, retaining PostgreSQL microseconds when JavaScript milliseconds tie. Invalid endpoints return null. */
export function compareScheduleInstants(first: string, second: string): number | null {
  const firstMillis = Date.parse(first)
  const secondMillis = Date.parse(second)
  if (!Number.isFinite(firstMillis) || !Number.isFinite(secondMillis)) return null
  return firstMillis - secondMillis || subMillisecondMicroseconds(first) - subMillisecondMicroseconds(second)
}

export function parseInstantPoint(value: string | null) {
  if (!value) return null
  const millis = Date.parse(value)
  return Number.isFinite(millis) ? { millis, fraction: subMillisecondMicroseconds(value) } : null
}

type InstantPoint = NonNullable<ReturnType<typeof parseInstantPoint>>

export function compareInstantPoints(first: InstantPoint, second: InstantPoint) {
  return first.millis - second.millis || first.fraction - second.fraction
}

/** Check every half-open interval, sorting parsed endpoints without changing form order. */
export function validScheduleIntervals(
  rows: readonly { starts_at: string | null; ends_at: string | null }[],
) {
  const intervals: { start: InstantPoint; end: InstantPoint }[] = []
  for (const { starts_at, ends_at } of rows) {
    const start = parseInstantPoint(starts_at)
    const end = parseInstantPoint(ends_at)
    if (!start || !end || compareInstantPoints(start, end) >= 0) return false
    intervals.push({ start, end })
  }
  intervals.sort((a, b) => compareInstantPoints(a.start, b.start))
  return intervals.every(
    (item, index) => index === 0 || compareInstantPoints(item.start, intervals[index - 1]!.end) >= 0,
  )
}

const zoneCheckCache = new Map<string, boolean>()
const maxZoneCheckCache = 512

/** Validate an IANA time zone name without accepting fixed numeric offsets. */
export function validZone(zone: string): boolean {
  if (!zone || typeof zone !== 'string') return false
  const cached = zoneCheckCache.get(zone)
  if (cached !== undefined) return cached
  let ok = false
  if (!/^[+-]/.test(zone.trim()) && !/^UTC[+-]/i.test(zone.trim()) && !/^GMT[+-]/i.test(zone.trim())) {
    try {
      new Intl.DateTimeFormat('en-US', { timeZone: zone }).format(0)
      ok = true
    } catch {
      ok = false
    }
  }
  if (zoneCheckCache.size >= maxZoneCheckCache) {
    zoneCheckCache.delete(zoneCheckCache.keys().next().value!)
  }
  zoneCheckCache.set(zone, ok)
  return ok
}

export type WallClockParts = {
  year: number
  month: number
  day: number
  hour: number
  minute: number
  second: number
}

const wallClockFormatters = new Map<string, Intl.DateTimeFormat>()
const maxWallClockFormatters = 64

function getWallClockFormatter(zone: string): Intl.DateTimeFormat {
  let formatter = wallClockFormatters.get(zone)
  if (!formatter) {
    formatter = new Intl.DateTimeFormat('en-US', {
      timeZone: zone,
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    })
    if (wallClockFormatters.size >= maxWallClockFormatters) {
      wallClockFormatters.delete(wallClockFormatters.keys().next().value!)
    }
    wallClockFormatters.set(zone, formatter)
  }
  return formatter
}

function daysInCivilMonth(year: number, month: number): number {
  return new Date(Date.UTC(year, month, 0)).getUTCDate()
}

function validCivilDate(year: number, month: number, day: number): boolean {
  if (!Number.isInteger(year) || !Number.isInteger(month) || !Number.isInteger(day)) return false
  if (month < 1 || month > 12) return false
  return day >= 1 && day <= daysInCivilMonth(year, month)
}

function validWallClock(parts: WallClockParts): boolean {
  return (
    validCivilDate(parts.year, parts.month, parts.day) &&
    Number.isInteger(parts.hour) &&
    parts.hour >= 0 &&
    parts.hour <= 23 &&
    Number.isInteger(parts.minute) &&
    parts.minute >= 0 &&
    parts.minute <= 59 &&
    Number.isInteger(parts.second) &&
    parts.second >= 0 &&
    parts.second <= 59
  )
}

function zonedAsUtcMs(epochMs: number, zone: string): number {
  const parts = getWallClockFormatter(zone).formatToParts(epochMs)
  let year = 0
  let month = 0
  let day = 0
  let hour = 0
  let minute = 0
  let second = 0
  for (const part of parts) {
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
  return Date.UTC(year, month - 1, day, hour, minute, second)
}

function zoneOffsetMs(epochMs: number, zone: string): number {
  return zonedAsUtcMs(epochMs, zone) - Math.floor(epochMs / 1000) * 1000
}

const strictIsoOffsetPattern =
  /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,9}))?)?(Z|([+-])(\d{2}):(\d{2}))$/i

/** Strictly validate an ISO 8601 instant with explicit offset and return UTC epoch ms (or null). */
export function parseIsoOffsetEpochMs(value: string): number | null {
  const match = strictIsoOffsetPattern.exec(value)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const hour = Number(match[4])
  const minute = Number(match[5])
  const second = match[6] ? Number(match[6]) : 0
  const fracMs = match[7] ? Number(match[7].slice(0, 3).padEnd(3, '0')) : 0
  if (!validWallClock({ year, month, day, hour, minute, second })) return null
  let offsetMs = 0
  if (match[8]!.toUpperCase() !== 'Z') {
    const sign = match[9] === '-' ? -1 : 1
    const offHour = Number(match[10])
    const offMinute = Number(match[11])
    if (offHour > 23 || offMinute > 59) return null
    offsetMs = sign * (offHour * 60 + offMinute) * 60_000
  }
  return Date.UTC(year, month - 1, day, hour, minute, second, fracMs) - offsetMs
}

/**
 * Resolve a civil wall-clock timestamp in an IANA zone to UTC epoch ms, matching
 * Luxon `DateTime.fromObject(..., { zone })` + `firstLocalInstant(...)`.
 * On autumn folds, chooses the earlier occurrence; on spring-forward gaps, shifts forward using the pre-transition offset.
 */
export function zonedWallClockToFirstEpochMs(parts: WallClockParts, zone: string): number | null {
  if (!validWallClock(parts) || !validZone(zone)) return null
  const targetUtc = Date.UTC(parts.year, parts.month - 1, parts.day, parts.hour, parts.minute, parts.second)
  if (zone === 'UTC' || zone === 'Etc/UTC') return targetUtc
  const probeSpan = 36 * 3_600_000
  const offBefore = zoneOffsetMs(targetUtc - probeSpan, zone)
  const offMid = zoneOffsetMs(targetUtc, zone)
  const offAfter = zoneOffsetMs(targetUtc + probeSpan, zone)
  const offsets = new Set<number>([offBefore, offMid, offAfter])
  // Check exact realizations across candidate offsets to handle 30m/45m/1h DST folds accurately.
  let earliestExact: number | null = null
  for (const offset of offsets) {
    const candidate = targetUtc - offset
    if (zonedAsUtcMs(candidate, zone) === targetUtc) {
      if (earliestExact === null || candidate < earliestExact) earliestExact = candidate
    }
  }
  if (earliestExact !== null) return earliestExact
  // Spring-forward gap: match Luxon's forward adjustment using the pre-transition offset.
  const preCandidate = targetUtc - offBefore
  const postOffset = zoneOffsetMs(preCandidate, zone)
  if (zonedAsUtcMs(targetUtc - postOffset, zone) === targetUtc) {
    return targetUtc - postOffset
  }
  return preCandidate
}

const strictIsoDatePattern = /^(\d{4})-(\d{2})-(\d{2})$/

/** Validate a civil YYYY-MM-DD date and return UTC midnight epoch ms, or null. */
export function parseCivilDate(isoDate: string): { year: number; month: number; day: number } | null {
  const match = strictIsoDatePattern.exec(isoDate)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  return validCivilDate(year, month, day) ? { year, month, day } : null
}

/** Add whole civil calendar days to a validated YYYY-MM-DD date string. */
export function addCalendarDays(isoDate: string, days: number): string {
  const parsed = parseCivilDate(isoDate)
  if (!parsed) throw new Error('invalid_date')
  const dt = new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day + days))
  const y = String(dt.getUTCFullYear()).padStart(4, '0')
  const m = String(dt.getUTCMonth() + 1).padStart(2, '0')
  const d = String(dt.getUTCDate()).padStart(2, '0')
  return `${y}-${m}-${d}`
}

/** Whole-day difference `later - earlier` between two validated YYYY-MM-DD civil dates. */
export function diffCalendarDays(earlier: string, later: string): number {
  const a = parseCivilDate(earlier)
  const b = parseCivilDate(later)
  if (!a || !b) return Number.NaN
  return Math.round(
    (Date.UTC(b.year, b.month - 1, b.day) - Date.UTC(a.year, a.month - 1, a.day)) / 86_400_000,
  )
}

/** Resolve local start-of-day (00:00:00, first occurrence on DST transitions) to UTC epoch ms. */
export function startOfLocalDayEpochMs(isoDate: string, zone: string): number | null {
  const parsed = parseCivilDate(isoDate)
  if (!parsed) return null
  return zonedWallClockToFirstEpochMs({ ...parsed, hour: 0, minute: 0, second: 0 }, zone)
}

/** Format epoch ms as UTC ISO string matching Luxon's `.toUTC().toISO()`. */
export function formatUtcIso(epochMs: number): string {
  return new Date(epochMs).toISOString()
}
