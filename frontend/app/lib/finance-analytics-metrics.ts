/** Pure zero-RPC client-side analytics derived from already-loaded finance series, invoices, earnings, and commissions. */
import { exactAmount, exactCents } from '../../shared/finance/exact-money'
import type { CommissionRow } from './commission-report'
import type { FinanceInvoice, FinanceOverview, financeCurrencies } from './finance'
import type { Earning } from './finance-details'
import type { AnalyticsCurrency, AnalyticsReport } from './finance-report-schema'
import type { Tone } from './tones'

export type FinanceCurrencyCode = (typeof financeCurrencies)[number]

export interface PeriodDelta {
  current: number
  previous: number
  diff: number
  percent: number | null
}

export interface FinancialRatios {
  marginPercent: number | null
  payoutRatioPercent: number | null
  collectionRatePercent: number | null
  netCashflow: number | null
  avgHourlyRate: number | null
}

export interface AgingBucket {
  key: 'not_due' | '0-30' | '31-60' | '61-90' | '90+'
  label: string
  count: number
  amount: number
}

export interface CurrencyAgingSummary {
  currency: FinanceCurrencyCode
  openTotal: number
  openCount: number
  overdueTotal: number
  overdueCount: number
  dsoDays: number | null
  avgOpenAgeDays: number | null
  buckets: AgingBucket[]
}

export interface UnbilledBacklogSummary {
  currency: FinanceCurrencyCode
  total: number
  count: number
  readyToBill: number
  readyCount: number
  inReview: number
  inReviewCount: number
  expected: number
  expectedCount: number
}

export interface TopBreakdownEntry {
  key: string
  id: string | null
  name: string
  gross: number | null
  net: number | null
  platform: number | null
  count: number
  sharePercent: number | null
}

export interface OverviewSeriesSummary {
  currency: FinanceCurrencyCode
  invoiced: number
  paid: number
  outstanding: number
  collectionRatePercent: number | null
  momInvoiced: PeriodDelta | null
  yoyInvoiced: PeriodDelta | null
  momPaid: PeriodDelta | null
  yoyPaid: PeriodDelta | null
}

export interface AnalyticsSeriesSummary {
  currency: AnalyticsCurrency
  totalGross: number | null
  totalNet: number | null
  totalMargin: number | null
  customerCash: number | null
  lecturerCash: number | null
  totalHours: number
  ratios: FinancialRatios
  momVolume: PeriodDelta | null
  yoyVolume: PeriodDelta | null
  momMargin: PeriodDelta | null
  yoyMargin: PeriodDelta | null
}

function finite(value: number | null | undefined): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

function toCents(value: number | string | null | undefined): number | null {
  if (value === null || value === undefined) return null
  const num = typeof value === 'string' ? Number(value) : value
  if (!Number.isFinite(num)) return null
  return exactCents(num) ?? Math.round(num * 100)
}

function fromCents(cents: number): number {
  return exactAmount(cents) ?? Math.round(cents) / 100
}

function round1(value: number): number {
  return Math.round(value * 10) / 10
}

function percentOf(part: number, whole: number): number | null {
  if (!Number.isFinite(part) || !Number.isFinite(whole) || whole <= 0) return null
  return round1((part / whole) * 100)
}

function monthKey(raw: string): string {
  return raw.slice(0, 7)
}

function previousYearMonth(ym: string): string | null {
  const match = /^(\d{4})-(\d{2})$/.exec(ym)
  if (!match) return null
  return `${Number(match[1]) - 1}-${match[2]}`
}

function parseIsoDayUtc(isoDate: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(isoDate)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const ms = Date.UTC(year, month - 1, day)
  if (!Number.isFinite(ms)) return null
  return ms
}

function dayDiff(laterIso: string, earlierIso: string): number | null {
  const later = parseIsoDayUtc(laterIso)
  const earlier = parseIsoDayUtc(earlierIso)
  if (later === null || earlier === null) return null
  return Math.floor((later - earlier) / 86_400_000)
}

/** Computes absolute and relative delta between a current and previous numeric value. */
export function computePeriodDelta(current: number | null, previous: number | null): PeriodDelta | null {
  const curCents = toCents(current)
  const prevCents = toCents(previous)
  if (curCents === null || prevCents === null) return null
  const diffCents = curCents - prevCents
  const percent = prevCents === 0 ? null : round1((diffCents / Math.abs(prevCents)) * 100)
  return {
    current: fromCents(curCents),
    previous: fromCents(prevCents),
    diff: fromCents(diffCents),
    percent,
  }
}

/** Formats a PeriodDelta as a signed German percentage string (e.g. "+12,5 %") or null when unavailable. */
export function formatDeltaPercent(delta: PeriodDelta | null): string | null {
  if (!delta || delta.percent === null) return null
  const sign = delta.percent > 0 ? '+' : delta.percent < 0 ? '−' : ''
  const formatted = Math.abs(delta.percent).toLocaleString('de-DE', {
    minimumFractionDigits: Math.abs(delta.percent) % 1 === 0 ? 0 : 1,
    maximumFractionDigits: 1,
  })
  return `${sign}${formatted} %`
}

/** Maps a PeriodDelta to a semantic Tone based on whether growth is favorable. */
export function deltaTone(delta: PeriodDelta | null, favorableWhenPositive = true): Tone {
  if (!delta || delta.diff === 0) return 'blue'
  const positive = delta.diff > 0
  return positive === favorableWhenPositive ? 'mint' : 'pink'
}

/** Computes MoM (latest vs previous month) and YoY (latest vs same month last year) deltas from a dated series. */
export function computeSeriesDeltas(points: readonly { month: string; value: number | null }[]): {
  mom: PeriodDelta | null
  yoy: PeriodDelta | null
} {
  const normalized = points
    .map((point) => ({ ym: monthKey(point.month), value: point.value }))
    .filter((point) => /^\d{4}-\d{2}$/.test(point.ym) && finite(point.value))
    .sort((a, b) => a.ym.localeCompare(b.ym))
  if (!normalized.length) return { mom: null, yoy: null }
  const latest = normalized.at(-1)!
  const prev = normalized.length >= 2 ? normalized.at(-2)! : null
  const yoyKey = previousYearMonth(latest.ym)
  const yoyMatch = yoyKey ? normalized.find((item) => item.ym === yoyKey) : undefined
  return {
    mom: prev ? computePeriodDelta(latest.value, prev.value) : null,
    yoy: yoyMatch ? computePeriodDelta(latest.value, yoyMatch.value) : null,
  }
}

/** Computes margin %, payout ratio %, collection rate %, net cashflow, and average hourly rate. */
export function computeFinancialRatios(input: {
  gross?: number | null
  lecturerNet?: number | null
  platformMargin?: number | null
  invoiced?: number | null
  paid?: number | null
  customerCash?: number | null
  lecturerCash?: number | null
  expenses?: number | null
  totalAmount?: number | null
  totalMinutes?: number | null
}): FinancialRatios {
  const grossCents = toCents(input.gross)
  const netCents = toCents(input.lecturerNet)
  const marginCents = toCents(input.platformMargin)
  const invoicedCents = toCents(input.invoiced)
  const paidCents = toCents(input.paid)
  const customerCashCents = toCents(input.customerCash)
  const lecturerCashCents = toCents(input.lecturerCash)
  const expensesCents = toCents(input.expenses)
  const amountCents = toCents(input.totalAmount)
  const minutes = finite(input.totalMinutes) && input.totalMinutes > 0 ? input.totalMinutes : 0

  const derivedMargin =
    marginCents !== null
      ? marginCents
      : grossCents !== null && netCents !== null
        ? grossCents - netCents
        : null

  const hasCashflow = customerCashCents !== null || lecturerCashCents !== null || expensesCents !== null
  const netCashflow = hasCashflow
    ? fromCents((customerCashCents ?? 0) - (lecturerCashCents ?? 0) - (expensesCents ?? 0))
    : null

  const avgHourlyRate =
    amountCents !== null && minutes > 0 ? fromCents(Math.round(amountCents / (minutes / 60))) : null

  return {
    marginPercent:
      derivedMargin !== null && grossCents !== null ? percentOf(derivedMargin, grossCents) : null,
    payoutRatioPercent: netCents !== null && grossCents !== null ? percentOf(netCents, grossCents) : null,
    collectionRatePercent:
      paidCents !== null && invoicedCents !== null ? percentOf(paidCents, invoicedCents) : null,
    netCashflow,
    avgHourlyRate,
  }
}

/** Summarizes a single currency from FinanceOverview with collection rate and MoM/YoY deltas. */
export function summarizeOverviewSeries(
  overview: FinanceOverview,
  currency: FinanceCurrencyCode,
): OverviewSeriesSummary | null {
  const group = overview.totals.find((item) => item.currency === currency)
  if (!group) return null
  const invoicedCents = toCents(group.invoiced) ?? 0
  const paidCents = toCents(group.paid) ?? 0
  const outstandingCents = toCents(group.outstanding) ?? 0
  const monthRows = overview.months
    .filter((entry) => entry.currency === currency)
    .sort((a, b) => a.month.localeCompare(b.month))
  const invoicedDeltas = computeSeriesDeltas(
    monthRows.map((entry) => ({ month: entry.month, value: Number(entry.invoiced) })),
  )
  const paidDeltas = computeSeriesDeltas(
    monthRows.map((entry) => ({ month: entry.month, value: Number(entry.paid) })),
  )
  return {
    currency,
    invoiced: fromCents(invoicedCents),
    paid: fromCents(paidCents),
    outstanding: fromCents(outstandingCents),
    collectionRatePercent: percentOf(paidCents, invoicedCents),
    momInvoiced: invoicedDeltas.mom,
    yoyInvoiced: invoicedDeltas.yoy,
    momPaid: paidDeltas.mom,
    yoyPaid: paidDeltas.yoy,
  }
}

function addOptionalCents(current: number | null, value: number | null | undefined): number | null {
  const cents = toCents(value)
  if (cents === null) return current
  return (current ?? 0) + cents
}

/** Summarizes an AnalyticsReport month series for one currency with zero extra RPC calls. */
export function summarizeAnalyticsSeries(
  months: AnalyticsReport['months'],
  currency: AnalyticsCurrency,
  options?: { expensesTotal?: number | null; preferNetForHourlyRate?: boolean },
): AnalyticsSeriesSummary {
  let grossCents: number | null = null
  let netCents: number | null = null
  let marginCents: number | null = null
  let customerCashCents: number | null = null
  let lecturerCashCents: number | null = null
  let pastMinutes = 0
  let futureMinutes = 0

  const volumePoints: { month: string; value: number | null }[] = []
  const marginPoints: { month: string; value: number | null }[] = []

  for (const month of months) {
    pastMinutes += finite(month.past_minutes) ? month.past_minutes : 0
    futureMinutes += finite(month.future_minutes) ? month.future_minutes : 0
    const amounts = month.currencies[currency]
    const pastGross = amounts?.past_gross ?? null
    const futureGross = amounts?.future_gross ?? null
    const pastNet = amounts?.past_net ?? null
    const futureNet = amounts?.future_net ?? null
    const monthMargin = amounts?.known_platform_margin ?? null

    grossCents = addOptionalCents(grossCents, pastGross)
    grossCents = addOptionalCents(grossCents, futureGross)
    netCents = addOptionalCents(netCents, pastNet)
    netCents = addOptionalCents(netCents, futureNet)
    marginCents = addOptionalCents(marginCents, monthMargin)
    customerCashCents = addOptionalCents(customerCashCents, amounts?.customer_cash)
    lecturerCashCents = addOptionalCents(lecturerCashCents, amounts?.lecturer_cash)

    const monthVolumeCents =
      options?.preferNetForHourlyRate || (pastGross === null && futureGross === null)
        ? addOptionalCents(addOptionalCents(null, pastNet), futureNet)
        : addOptionalCents(addOptionalCents(null, pastGross), futureGross)
    volumePoints.push({
      month: month.month,
      value: monthVolumeCents !== null ? fromCents(monthVolumeCents) : null,
    })
    marginPoints.push({
      month: month.month,
      value: finite(monthMargin) ? monthMargin : null,
    })
  }

  const totalMinutes = pastMinutes + futureMinutes
  const volumeDeltas = computeSeriesDeltas(volumePoints)
  const marginDeltas = computeSeriesDeltas(marginPoints)
  const gross = grossCents !== null ? fromCents(grossCents) : null
  const net = netCents !== null ? fromCents(netCents) : null
  const margin = marginCents !== null ? fromCents(marginCents) : null
  const customerCash = customerCashCents !== null ? fromCents(customerCashCents) : null
  const lecturerCash = lecturerCashCents !== null ? fromCents(lecturerCashCents) : null
  const rateBasis = options?.preferNetForHourlyRate || gross === null ? net : gross

  return {
    currency,
    totalGross: gross,
    totalNet: net,
    totalMargin: margin,
    customerCash,
    lecturerCash,
    totalHours: Math.round((totalMinutes / 60) * 100) / 100,
    ratios: computeFinancialRatios({
      gross,
      lecturerNet: net,
      platformMargin: margin,
      invoiced: gross,
      paid: customerCash,
      customerCash,
      lecturerCash,
      expenses: options?.expensesTotal ?? null,
      totalAmount: rateBasis,
      totalMinutes,
    }),
    momVolume: volumeDeltas.mom,
    yoyVolume: volumeDeltas.yoy,
    momMargin: marginDeltas.mom,
    yoyMargin: marginDeltas.yoy,
  }
}

const agingDefinitions: readonly { key: AgingBucket['key']; label: string }[] = [
  { key: 'not_due', label: 'Noch nicht fällig' },
  { key: '0-30', label: '0–30 Tage überfällig' },
  { key: '31-60', label: '31–60 Tage überfällig' },
  { key: '61-90', label: '61–90 Tage überfällig' },
  { key: '90+', label: '90+ Tage überfällig' },
]

/** Computes overdue aging buckets (0–30 / 31–60 / 61–90 / 90+ days) and real DSO per currency from loaded invoices. */
export function computeOverdueAgingAndDso(
  invoices: readonly FinanceInvoice[],
  asOfIso: string,
  periodDays = 90,
): CurrencyAgingSummary[] {
  const windowDays = Math.max(1, Math.round(periodDays))
  type Accumulator = {
    openCents: number
    openCount: number
    overdueCents: number
    overdueCount: number
    periodSalesCents: number
    openAgeDaysSum: number
    openAgeCount: number
    buckets: Record<AgingBucket['key'], { count: number; cents: number }>
  }
  const byCurrency = new Map<FinanceCurrencyCode, Accumulator>()

  for (const invoice of invoices) {
    if (invoice.status === 'cancelled' || invoice.status === 'rejected') continue
    const totalCents = toCents(invoice.total_amount) ?? 0
    const paidCents = toCents(invoice.paid_amount) ?? 0
    const openCents = Math.max(0, totalCents - paidCents)

    let acc = byCurrency.get(invoice.currency)
    if (!acc) {
      acc = {
        openCents: 0,
        openCount: 0,
        overdueCents: 0,
        overdueCount: 0,
        periodSalesCents: 0,
        openAgeDaysSum: 0,
        openAgeCount: 0,
        buckets: {
          not_due: { count: 0, cents: 0 },
          '0-30': { count: 0, cents: 0 },
          '31-60': { count: 0, cents: 0 },
          '61-90': { count: 0, cents: 0 },
          '90+': { count: 0, cents: 0 },
        },
      }
      byCurrency.set(invoice.currency, acc)
    }

    const issuedAge = dayDiff(asOfIso, invoice.issued_on)
    if (issuedAge !== null && issuedAge >= 0 && issuedAge < windowDays) {
      acc.periodSalesCents += totalCents
    }

    if (invoice.status === 'paid' || openCents <= 0) continue

    acc.openCents += openCents
    acc.openCount++
    if (issuedAge !== null && issuedAge >= 0) {
      acc.openAgeDaysSum += issuedAge
      acc.openAgeCount++
    }

    const pastDue = dayDiff(asOfIso, invoice.due_on)
    let bucketKey: AgingBucket['key'] = 'not_due'
    if (pastDue !== null && pastDue >= 0) {
      acc.overdueCents += openCents
      acc.overdueCount++
      if (pastDue <= 30) bucketKey = '0-30'
      else if (pastDue <= 60) bucketKey = '31-60'
      else if (pastDue <= 90) bucketKey = '61-90'
      else bucketKey = '90+'
    }
    acc.buckets[bucketKey].count++
    acc.buckets[bucketKey].cents += openCents
  }

  return [...byCurrency.entries()]
    .filter(([, acc]) => acc.openCount > 0 || acc.periodSalesCents > 0)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([currency, acc]) => ({
      currency,
      openTotal: fromCents(acc.openCents),
      openCount: acc.openCount,
      overdueTotal: fromCents(acc.overdueCents),
      overdueCount: acc.overdueCount,
      dsoDays: acc.periodSalesCents > 0 ? round1((acc.openCents / acc.periodSalesCents) * windowDays) : null,
      avgOpenAgeDays: acc.openAgeCount > 0 ? round1(acc.openAgeDaysSum / acc.openAgeCount) : null,
      buckets: agingDefinitions.map(({ key, label }) => ({
        key,
        label,
        count: acc.buckets[key].count,
        amount: fromCents(acc.buckets[key].cents),
      })),
    }))
}

/** Computes unbilled backlog per currency from already-loaded earnings snapshots. */
export function computeUnbilledBacklog(
  earnings: readonly Earning[],
  asOfMs = Date.now(),
): UnbilledBacklogSummary[] {
  const byCurrency = new Map<
    FinanceCurrencyCode,
    {
      totalCents: number
      count: number
      readyCents: number
      readyCount: number
      reviewCents: number
      reviewCount: number
      expectedCents: number
      expectedCount: number
    }
  >()

  for (const row of earnings) {
    if (row.invoice_id || row.stage === 'paid' || row.stage === 'invoiced') continue
    const cents = toCents(row.total_amount)
    if (cents === null || cents <= 0) continue

    const entry = byCurrency.get(row.currency) ?? {
      totalCents: 0,
      count: 0,
      readyCents: 0,
      readyCount: 0,
      reviewCents: 0,
      reviewCount: 0,
      expectedCents: 0,
      expectedCount: 0,
    }
    entry.totalCents += cents
    entry.count++

    const eligibleMs = row.invoice_eligible_at ? Date.parse(row.invoice_eligible_at) : Number.NaN
    if (row.invoice_review_required || row.stage === 'review') {
      entry.reviewCents += cents
      entry.reviewCount++
    } else if (Number.isFinite(eligibleMs) && eligibleMs <= asOfMs) {
      entry.readyCents += cents
      entry.readyCount++
    } else {
      entry.expectedCents += cents
      entry.expectedCount++
    }
    byCurrency.set(row.currency, entry)
  }

  return [...byCurrency.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([currency, entry]) => ({
      currency,
      total: fromCents(entry.totalCents),
      count: entry.count,
      readyToBill: fromCents(entry.readyCents),
      readyCount: entry.readyCount,
      inReview: fromCents(entry.reviewCents),
      inReviewCount: entry.reviewCount,
      expected: fromCents(entry.expectedCents),
      expectedCount: entry.expectedCount,
    }))
}

/** Computes Top Companies and Top Lecturers revenue/fee breakdowns for one currency from commission rows. */
export function computeTopBreakdowns(
  rows: readonly CommissionRow[],
  currency: string,
  limit = 5,
): { companies: TopBreakdownEntry[]; lecturers: TopBreakdownEntry[] } {
  const scoped = rows.filter((row) => row.currency === currency)
  const cap = Math.max(1, Math.floor(limit))

  const build = (mode: 'company' | 'lecturer'): TopBreakdownEntry[] => {
    const map = new Map<
      string,
      {
        id: string | null
        name: string
        grossCents: number | null
        netCents: number | null
        platformCents: number | null
        count: number
      }
    >()
    let totalBasisCents = 0
    for (const row of scoped) {
      if (mode === 'lecturer' && !row.lecturer_id && !row.lecturer_name) continue
      const id = mode === 'company' ? row.organisation_id : row.lecturer_id
      const name =
        mode === 'company'
          ? row.organisation_name?.trim() || 'Ohne Organisation'
          : row.lecturer_name?.trim() || 'Unbekannte Lehrkraft'
      const key = id ?? name
      const bucket = map.get(key) ?? {
        id,
        name,
        grossCents: null,
        netCents: null,
        platformCents: null,
        count: 0,
      }
      bucket.count++
      bucket.grossCents = addOptionalCents(bucket.grossCents, row.gross_total_amount)
      bucket.netCents = addOptionalCents(bucket.netCents, row.lecturer_net_total_amount)
      bucket.platformCents = addOptionalCents(bucket.platformCents, row.platform_total_amount)
      const basis = toCents(row.gross_total_amount) ?? toCents(row.lecturer_net_total_amount) ?? 0
      totalBasisCents += Math.max(0, basis)
      map.set(key, bucket)
    }

    return [...map.entries()]
      .map(([key, bucket]) => {
        const entryBasis = Math.max(0, bucket.grossCents ?? bucket.netCents ?? 0)
        return {
          key,
          id: bucket.id,
          name: bucket.name,
          gross: bucket.grossCents !== null ? fromCents(bucket.grossCents) : null,
          net: bucket.netCents !== null ? fromCents(bucket.netCents) : null,
          platform: bucket.platformCents !== null ? fromCents(bucket.platformCents) : null,
          count: bucket.count,
          sharePercent: totalBasisCents > 0 ? percentOf(entryBasis, totalBasisCents) : null,
        }
      })
      .sort(
        (a, b) =>
          (b.gross ?? -1) - (a.gross ?? -1) ||
          (b.net ?? -1) - (a.net ?? -1) ||
          b.count - a.count ||
          a.name.localeCompare(b.name, 'de'),
      )
      .slice(0, cap)
  }

  return {
    companies: build('company'),
    lecturers: build('lecturer'),
  }
}
