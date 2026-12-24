/** Pure geometry helpers for the finance SVG charts (no DOM, no colours). */
import { exactAmount, exactCents } from '../../shared/finance/exact-money'

export type ChartSeries = { key: string; label: string; values: readonly (number | null)[] }
export type ChartPoint = { x: number; y: number }
export type BarRect = { series: number; index: number; x: number; y: number; width: number; height: number }
export type DonutSlice = { label: string; value: number; share: number; dash: number; offset: number }

export const chartWidth = 100
export const chartHeight = 50

/** Literal class names so Tailwind can discover them; indexed by series position. */
export const seriesPalette = [
  { fill: 'fill-primary', stroke: 'stroke-primary', swatch: 'bg-primary' },
  { fill: 'fill-success', stroke: 'stroke-success', swatch: 'bg-success' },
  { fill: 'fill-warning', stroke: 'stroke-warning', swatch: 'bg-warning' },
  { fill: 'fill-info', stroke: 'stroke-info', swatch: 'bg-info' },
  { fill: 'fill-danger', stroke: 'stroke-danger', swatch: 'bg-danger' },
  { fill: 'fill-brand', stroke: 'stroke-brand', swatch: 'bg-brand' },
] as const

export function paletteAt(index: number) {
  return seriesPalette[((index % seriesPalette.length) + seriesPalette.length) % seriesPalette.length]!
}

function finite(value: number | null | undefined): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

/** Rounds a maximum up to a 1/2/2.5/5/10 step so axes end on a readable value. */
export function niceMax(value: number): number {
  if (!finite(value) || value <= 0) return 1
  const exponent = Math.floor(Math.log10(value))
  const base = 10 ** exponent
  const fraction = value / base
  const step = [1, 2, 2.5, 5, 10].find((candidate) => fraction <= candidate + 1e-9) ?? 10
  return step * base
}

export function seriesMax(series: readonly ChartSeries[]): number {
  let max = 0
  for (const entry of series) for (const value of entry.values) if (finite(value) && value > max) max = value
  return max
}

export function seriesMin(series: readonly ChartSeries[]): number {
  let min = 0
  for (const entry of series) for (const value of entry.values) if (finite(value) && value < min) min = value
  return min
}

export function niceBounds(minValue: number, maxValue: number): { min: number; max: number } {
  const neg = minValue < 0 ? -niceMax(Math.abs(minValue)) : 0
  const pos = maxValue > 0 ? niceMax(maxValue) : neg < 0 ? 0 : 1
  return { min: neg, max: pos }
}

/** Running total; unknown (null) months keep the previous total instead of resetting it. */
export function cumulative(values: readonly (number | null)[]): number[] {
  let total = 0
  return values.map((value) => {
    if (finite(value)) total += value
    return Math.round(total * 100) / 100
  })
}

export function sumKnown(values: readonly (number | null | undefined)[]): number {
  return Math.round(values.reduce<number>((sum, value) => sum + (finite(value) ? value : 0), 0) * 100) / 100
}

/** Grouped bars; every category gets a slot, bars inside the slot share it evenly. Supports negative values below zero baseline. */
export function barRects(
  series: readonly ChartSeries[],
  count: number,
  max: number,
  width = chartWidth,
  height = chartHeight,
  min = 0,
): BarRect[] {
  const span = max - min
  if (!series.length || count <= 0 || span <= 0) return []
  const zeroY = (max / span) * height
  const slot = width / count
  const gap = slot * 0.2
  const bar = (slot - gap) / series.length
  const rects: BarRect[] = []
  series.forEach((entry, seriesIndex) => {
    for (let index = 0; index < count; index++) {
      const value = entry.values[index]
      if (!finite(value) || value === 0) continue
      if (min === 0 && value < 0) continue
      const yVal = ((max - value) / span) * height
      const yTop = Math.max(0, Math.min(zeroY, yVal))
      const yBottom = Math.min(height, Math.max(zeroY, yVal))
      const barHeight = Math.max(0.4, yBottom - yTop)
      rects.push({
        series: seriesIndex,
        index,
        x: round(index * slot + gap / 2 + seriesIndex * bar),
        y: round(yTop),
        width: round(bar),
        height: round(barHeight),
      })
    }
  })
  return rects
}

/** Full X slot bounds for interactive bar hover/focus hit targets. */
export function barSlotBounds(
  count: number,
  index: number,
  width = chartWidth,
): { x: number; width: number } {
  if (count <= 0) return { x: 0, width: 0 }
  const slot = width / count
  return { x: round(index * slot), width: round(slot) }
}

/** X coordinate for an evenly spaced line chart index. */
export function linePointX(count: number, index: number, width = chartWidth): number {
  if (count <= 1) return round(width / 2)
  return round((index * width) / (count - 1))
}

/** Evenly distributed x-axis tick indices always including first and last when count > 1. */
export function xAxisTickIndices(count: number, maxTicks = 6): number[] {
  if (count <= 0) return []
  const limit = Math.max(2, Math.floor(maxTicks))
  if (count <= limit) return Array.from({ length: count }, (_, index) => index)
  const indices = new Set<number>()
  for (let slot = 0; slot < limit; slot++) {
    indices.add(Math.round((slot * (count - 1)) / (limit - 1)))
  }
  return [...indices].sort((a, b) => a - b)
}

/** Points on an evenly spaced x axis; null values leave a gap. Supports optional min < 0. */
export function linePoints(
  values: readonly (number | null)[],
  max: number,
  width = chartWidth,
  height = chartHeight,
  min = 0,
): (ChartPoint | null)[] {
  const span = max - min
  const step = values.length > 1 ? width / (values.length - 1) : 0
  return values.map((value, index) =>
    finite(value) && span > 0
      ? {
          x: round(values.length > 1 ? index * step : width / 2),
          y: round(height - Math.min(1, Math.max(0, (value - min) / span)) * height),
        }
      : null,
  )
}

/** SVG path that restarts (M) after every gap. */
export function linePath(points: readonly (ChartPoint | null)[]): string {
  let path = ''
  let open = false
  for (const point of points) {
    if (!point) {
      open = false
      continue
    }
    path += (open ? 'L' : 'M') + point.x + ' ' + point.y
    open = true
  }
  return path
}

/** Donut slices on a circle with `pathLength=100`; zero and negative values are dropped. */
export function donutSlices(entries: readonly { label: string; value: number }[]): DonutSlice[] {
  const positive = entries.filter((entry) => finite(entry.value) && entry.value > 0)
  const total = positive.reduce((sum, entry) => sum + entry.value, 0)
  if (total <= 0) return []
  let offset = 0
  return positive.map((entry) => {
    const share = (entry.value / total) * 100
    const slice = { label: entry.label, value: entry.value, share, dash: round(share), offset: round(offset) }
    offset += share
    return slice
  })
}

/** Evenly spaced y-axis tick values from 0 to max. */
export function axisTicks(max: number, count = 4): number[] {
  return Array.from({ length: count + 1 }, (_, index) => (max / count) * index)
}

function round(value: number): number {
  return Math.round(value * 100) / 100
}

function toCents(value: number): number {
  return exactCents(value) ?? Math.round(value * 100)
}

function fromCents(cents: number): number {
  return exactAmount(cents) ?? Math.round(cents) / 100
}

function sumOptionalCents(values: readonly (number | null)[]): number | null {
  let known = false
  let total = 0
  for (const value of values) {
    if (!finite(value)) continue
    known = true
    total += toCents(value)
  }
  return known ? fromCents(total) : null
}

/** Compact currency-free axis label such as 1,2k or 3,4 Mio. */
export function compactNumber(value: number): string {
  const abs = Math.abs(value)
  const format = (n: number) => n.toLocaleString('de-DE', { maximumFractionDigits: 1 })
  if (abs >= 1_000_000) return format(value / 1_000_000) + ' Mio.'
  if (abs >= 1_000) return format(value / 1_000) + 'k'
  return format(value)
}

export function monthLabel(month: string): string {
  const year = month.slice(2, 4)
  const index = Number(month.slice(5, 7)) - 1
  const names = ['Jan', 'Feb', 'Mär', 'Apr', 'Mai', 'Jun', 'Jul', 'Aug', 'Sep', 'Okt', 'Nov', 'Dez']
  return (names[index] ?? month.slice(5, 7)) + " '" + year
}

export type TrendRow = {
  currency: string
  total_amount: number
  stage: string
  invoice_eligible_at: string | null
}

/** Monthly earning totals (by invoice eligibility month) for one currency: all fees and the paid part. */
export function earningTrend(rows: readonly TrendRow[], currency: string) {
  const totals = new Map<string, { all: number; paid: number }>()
  for (const row of rows) {
    if (
      row.currency !== currency ||
      !row.invoice_eligible_at ||
      !/^\d{4}-\d{2}/.test(row.invoice_eligible_at)
    )
      continue
    const key = row.invoice_eligible_at.slice(0, 7) + '-01'
    const entry = totals.get(key) ?? { all: 0, paid: 0 }
    entry.all += row.total_amount
    if (row.stage === 'paid') entry.paid += row.total_amount
    totals.set(key, entry)
  }
  const months = [...totals.keys()].sort()
  return {
    months,
    all: months.map((month) => Math.round(totals.get(month)!.all * 100) / 100),
    paid: months.map((month) => Math.round(totals.get(month)!.paid * 100) / 100),
  }
}

export const maxScenarioExtra = 1_000_000

/** Validates local extra monthly net income input (0..1,000,000, up to 2 decimals). */
export function parseScenarioExtra(raw: string): { valid: boolean; amount: number } {
  const normalized = raw.trim().replace(',', '.')
  if (normalized === '') return { valid: true, amount: 0 }
  if (!/^(?:\d+(?:\.\d{1,2})?|\.\d{1,2})$/.test(normalized)) return { valid: false, amount: 0 }
  const amount = Number(normalized)
  if (!Number.isFinite(amount) || amount < 0 || amount > maxScenarioExtra || exactCents(amount) === null) {
    return { valid: false, amount: 0 }
  }
  return { valid: true, amount }
}

/** Returns the inclusive last calendar date (YYYY-MM-DD) for a month ISO date string in UTC. */
export function endOfMonthIso(monthIso: string): string {
  const year = Number(monthIso.slice(0, 4))
  const month = Number(monthIso.slice(5, 7))
  if (!Number.isInteger(year) || !Number.isInteger(month) || month < 1 || month > 12) return ''
  return new Date(Date.UTC(year, month, 0)).toISOString().slice(0, 10)
}

export type ScenarioMonthLike = {
  month: string
  forecast: boolean
  currencies: Record<string, { future_net: number | null } | undefined>
}

export type PersonalIncomeScenarioResult = {
  months: string[]
  labels: string[]
  eligible: boolean[]
  hasEligibleMonth: boolean
  hasForecast: boolean
  valid: boolean
  confirmed: (number | null)[]
  extra: (number | null)[]
  estimate: (number | null)[]
  confirmedTotal: number | null
  extraTotal: number | null
  estimateTotal: number | null
}

/** Computes a local personal income scenario applying extra net only to complete future months. */
export function personalIncomeScenario(input: {
  months: readonly ScenarioMonthLike[]
  currency: string
  extraRaw: string
  periodFrom: string
  periodThrough: string
  today: string
}): PersonalIncomeScenarioResult {
  const parsed = parseScenarioExtra(input.extraRaw)
  const forecastMonths = input.months.filter((entry) => entry.forecast)
  const eligible = forecastMonths.map((entry) => {
    const end = endOfMonthIso(entry.month)
    return (
      Boolean(end) &&
      entry.month > input.today &&
      entry.month >= input.periodFrom &&
      end <= input.periodThrough
    )
  })
  const confirmed = forecastMonths.map((entry) => entry.currencies[input.currency]?.future_net ?? null)
  const extra = eligible.map((isWhole) => (parsed.valid ? (isWhole ? parsed.amount : 0) : null))
  const estimate = confirmed.map((value, index) => {
    const added = extra[index]
    if (value === null || added === null || added === undefined) return null
    return fromCents(toCents(value) + toCents(added))
  })
  return {
    months: forecastMonths.map((entry) => entry.month),
    labels: forecastMonths.map((entry) => monthLabel(entry.month)),
    eligible,
    hasEligibleMonth: eligible.includes(true),
    hasForecast: confirmed.some((value) => value !== null),
    valid: parsed.valid,
    confirmed,
    extra,
    estimate,
    confirmedTotal: sumOptionalCents(confirmed),
    extraTotal: sumOptionalCents(extra),
    estimateTotal: sumOptionalCents(estimate),
  }
}

export type RevenueRowLike = {
  claim_id: string | null
  organisation_name: string | null
  title: string
  status: string
  currency: string
  gross_total_amount: number | null
  platform_total_amount: number | null
  lecturer_net_total_amount: number | null
  lecturer_name: string | null
}

export type RevenueFilter = {
  search: string
  status: 'all' | 'confirmed' | 'open'
  currency: string
}

export function filterCommissionRows<T extends RevenueRowLike>(
  rows: readonly T[],
  filter: RevenueFilter,
): T[] {
  const query = filter.search.trim().toLowerCase()
  return rows.filter((row) => {
    if (filter.status === 'confirmed' && row.claim_id === null) return false
    if (filter.status === 'open' && row.claim_id !== null) return false
    if (filter.currency && row.currency !== filter.currency) return false
    if (!query) return true
    const haystack = [row.title, row.organisation_name ?? '', row.lecturer_name ?? '', row.status]
      .join(' ')
      .toLowerCase()
    return haystack.includes(query)
  })
}

export type RevenueCurrencyTotal = {
  currency: string
  gross: number | null
  lecturerNet: number | null
  platform: number | null
  missingGross: number
  missingNet: number
  missingPlatform: number
  confirmedCount: number
  openCount: number
  count: number
}

const preferredCurrencies = ['EUR', 'AUD', 'USD', 'CHF']

/** Aggregates revenue, lecturer fees, and platform share separately per currency. */
export function commissionTotalsByCurrency(rows: readonly RevenueRowLike[]): RevenueCurrencyTotal[] {
  const map = new Map<
    string,
    {
      grossCents: number
      grossKnown: number
      missingGross: number
      netCents: number
      netKnown: number
      missingNet: number
      platformCents: number
      platformKnown: number
      missingPlatform: number
      confirmedCount: number
      openCount: number
      count: number
    }
  >()
  for (const row of rows) {
    const bucket = map.get(row.currency) ?? {
      grossCents: 0,
      grossKnown: 0,
      missingGross: 0,
      netCents: 0,
      netKnown: 0,
      missingNet: 0,
      platformCents: 0,
      platformKnown: 0,
      missingPlatform: 0,
      confirmedCount: 0,
      openCount: 0,
      count: 0,
    }
    bucket.count++
    if (row.claim_id !== null) bucket.confirmedCount++
    else bucket.openCount++
    if (finite(row.gross_total_amount)) {
      bucket.grossCents += toCents(row.gross_total_amount)
      bucket.grossKnown++
    } else bucket.missingGross++
    if (finite(row.lecturer_net_total_amount)) {
      bucket.netCents += toCents(row.lecturer_net_total_amount)
      bucket.netKnown++
    } else bucket.missingNet++
    if (finite(row.platform_total_amount)) {
      bucket.platformCents += toCents(row.platform_total_amount)
      bucket.platformKnown++
    } else bucket.missingPlatform++
    map.set(row.currency, bucket)
  }
  const rank = (code: string) => {
    const index = preferredCurrencies.indexOf(code)
    return index === -1 ? preferredCurrencies.length : index
  }
  return [...map.entries()]
    .sort(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b))
    .map(([currency, bucket]) => ({
      currency,
      gross: bucket.grossKnown > 0 ? fromCents(bucket.grossCents) : null,
      lecturerNet: bucket.netKnown > 0 ? fromCents(bucket.netCents) : null,
      platform: bucket.platformKnown > 0 ? fromCents(bucket.platformCents) : null,
      missingGross: bucket.missingGross,
      missingNet: bucket.missingNet,
      missingPlatform: bucket.missingPlatform,
      confirmedCount: bucket.confirmedCount,
      openCount: bucket.openCount,
      count: bucket.count,
    }))
}

/** Builds grouped bar series (gross, fees, platform share) by organisation or confirmation state. */
export function commissionBreakdownSeries(
  rows: readonly RevenueRowLike[],
  currency: string,
  maxGroups = 8,
): { labels: string[]; series: ChartSeries[] } {
  const scoped = rows.filter((row) => row.currency === currency)
  if (!scoped.length) return { labels: [], series: [] }
  const orgNames = new Set(scoped.map((row) => row.organisation_name?.trim() || 'Ohne Organisation'))
  const byState = orgNames.size <= 1
  const buckets = new Map<
    string,
    {
      grossCents: number
      grossKnown: boolean
      netCents: number
      netKnown: boolean
      platformCents: number
      platformKnown: boolean
    }
  >()
  for (const row of scoped) {
    const key = byState
      ? row.claim_id !== null
        ? 'Bestätigt'
        : 'Unbesetzt'
      : row.organisation_name?.trim() || 'Ohne Organisation'
    const bucket = buckets.get(key) ?? {
      grossCents: 0,
      grossKnown: false,
      netCents: 0,
      netKnown: false,
      platformCents: 0,
      platformKnown: false,
    }
    if (finite(row.gross_total_amount)) {
      bucket.grossCents += toCents(row.gross_total_amount)
      bucket.grossKnown = true
    }
    if (finite(row.lecturer_net_total_amount)) {
      bucket.netCents += toCents(row.lecturer_net_total_amount)
      bucket.netKnown = true
    }
    if (finite(row.platform_total_amount)) {
      bucket.platformCents += toCents(row.platform_total_amount)
      bucket.platformKnown = true
    }
    buckets.set(key, bucket)
  }
  const sorted = [...buckets.entries()].sort(
    ([, a], [, b]) =>
      b.grossCents - a.grossCents || b.netCents - a.netCents || b.platformCents - a.platformCents,
  )
  const cap = Math.max(2, maxGroups)
  const entries =
    sorted.length > cap
      ? [
          ...sorted.slice(0, cap - 1),
          [
            'Weitere',
            sorted.slice(cap - 1).reduce(
              (acc, [, entry]) => ({
                grossCents: acc.grossCents + entry.grossCents,
                grossKnown: acc.grossKnown || entry.grossKnown,
                netCents: acc.netCents + entry.netCents,
                netKnown: acc.netKnown || entry.netKnown,
                platformCents: acc.platformCents + entry.platformCents,
                platformKnown: acc.platformKnown || entry.platformKnown,
              }),
              {
                grossCents: 0,
                grossKnown: false,
                netCents: 0,
                netKnown: false,
                platformCents: 0,
                platformKnown: false,
              },
            ),
          ] as const,
        ]
      : sorted
  return {
    labels: entries.map(([label]) => label),
    series: [
      {
        key: 'gross',
        label: 'Umsatz',
        values: entries.map(([, b]) => (b.grossKnown ? fromCents(b.grossCents) : null)),
      },
      {
        key: 'net',
        label: 'Honorare',
        values: entries.map(([, b]) => (b.netKnown ? fromCents(b.netCents) : null)),
      },
      {
        key: 'platform',
        label: 'Plattformanteil',
        values: entries.map(([, b]) => (b.platformKnown ? fromCents(b.platformCents) : null)),
      },
    ],
  }
}
