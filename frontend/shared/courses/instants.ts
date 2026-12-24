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
