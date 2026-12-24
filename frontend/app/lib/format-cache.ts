const MAX_CACHE_ENTRIES = 64

const dateTimeFormatters = new Map<string, Intl.DateTimeFormat>()
const numberFormatters = new Map<string, Intl.NumberFormat>()
const collators = new Map<string, Intl.Collator>()

function canonicalKey(locale: string, options?: object): string {
  return (
    locale +
    '|' +
    JSON.stringify(
      Object.entries(options ?? {})
        .filter(([, value]) => value !== undefined)
        .sort(([a], [b]) => a.localeCompare(b)),
    )
  )
}

function getCached<T>(cache: Map<string, T>, key: string, create: () => T): T {
  const existing = cache.get(key)
  if (existing !== undefined) {
    cache.delete(key)
    cache.set(key, existing)
    return existing
  }
  const created = create()
  if (cache.size >= MAX_CACHE_ENTRIES) {
    const oldestKey = cache.keys().next().value
    if (oldestKey !== undefined) cache.delete(oldestKey)
  }
  cache.set(key, created)
  return created
}

export function getDateTimeFormatter(
  locale: string,
  options: Intl.DateTimeFormatOptions,
): Intl.DateTimeFormat {
  const key = canonicalKey(locale, options)
  return getCached(dateTimeFormatters, key, () => new Intl.DateTimeFormat(locale, options))
}

export function getNumberFormatter(locale: string, options: Intl.NumberFormatOptions): Intl.NumberFormat {
  const key = canonicalKey(locale, options)
  return getCached(numberFormatters, key, () => new Intl.NumberFormat(locale, options))
}

export function getCollator(locale: string, options?: Intl.CollatorOptions): Intl.Collator {
  const key = canonicalKey(locale, options)
  return getCached(collators, key, () => new Intl.Collator(locale, options))
}

export const deCollator: Intl.Collator = getCollator('de')

function toDate(value: Date | number | string): Date {
  return value instanceof Date ? value : new Date(value)
}

export function formatCurrencyDe(value: number, currency: string): string {
  return getNumberFormatter('de-DE', { style: 'currency', currency }).format(value)
}

export function formatDateDe(value: Date | number | string, timeZone?: string): string {
  return getDateTimeFormatter('de-DE', {
    dateStyle: 'medium',
    ...(timeZone ? { timeZone } : {}),
  }).format(toDate(value))
}

export function formatDateTimeDe(value: Date | number | string, timeZone?: string): string {
  return getDateTimeFormatter('de-DE', {
    dateStyle: 'medium',
    timeStyle: 'short',
    ...(timeZone ? { timeZone } : {}),
  }).format(toDate(value))
}

const BYTE_UNITS = ['B', 'KiB', 'MiB', 'GiB', 'TiB'] as const

export function formatBytesDe(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  let value = bytes
  let unitIndex = 0
  while (value >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    value /= 1024
    unitIndex++
  }
  const formatted = getNumberFormatter('de-DE', {
    maximumFractionDigits: unitIndex === 0 ? 0 : 1,
  }).format(value)
  return `${formatted} ${BYTE_UNITS[unitIndex]}`
}

export const formatBytes = formatBytesDe

export function money(value: number | string, currency: string): string {
  if (typeof value === 'number') return formatCurrencyDe(value, currency)
  // Preserve exact string totals even above the JavaScript safe integer range.
  const fmt = getNumberFormatter('de-DE', { style: 'currency', currency })
  const [whole, fraction = ''] = value.split('.')
  return fmt
    .formatToParts(whole === '-0' ? -0 : BigInt(whole!))
    .map((part) => (part.type === 'fraction' ? fraction.padEnd(2, '0') : part.value))
    .join('')
}
