import { describe, expect, it } from 'vitest'
import type { CommissionRow } from '../app/lib/commission-report'
import type { FinanceInvoice, FinanceOverview } from '../app/lib/finance'
import type { Earning } from '../app/lib/finance-details'
import type { AnalyticsReport } from '../app/lib/finance-report-schema'
import {
  computeFinancialRatios,
  computeOverdueAgingAndDso,
  computePeriodDelta,
  computeSeriesDeltas,
  computeTopBreakdowns,
  computeUnbilledBacklog,
  deltaTone,
  formatDeltaPercent,
  summarizeAnalyticsSeries,
  summarizeOverviewSeries,
} from '../app/lib/finance-analytics-metrics'

const uuid = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`

function makeInvoice(overrides: Partial<FinanceInvoice>): FinanceInvoice {
  return {
    id: uuid(1),
    user_id: uuid(10),
    user_name: 'Ada Beispiel',
    number: 'R-001',
    currency: 'EUR',
    status: 'approved',
    total_amount: 1000,
    paid_amount: 0,
    issued_on: '2026-11-01',
    due_on: '2026-12-01',
    created_at: '2026-11-01T10:00:00Z',
    ...overrides,
  }
}

function makeEarning(overrides: Partial<Earning>): Earning {
  return {
    claim_id: uuid(1),
    invoice_id: null,
    job_id: uuid(2),
    lecturer_id: uuid(3),
    title: 'Beispielkurs',
    lecturer_name: 'Ada Beispiel',
    currency: 'EUR',
    total_amount: 500,
    stage: 'completed',
    invoice_eligible_at: '2026-11-01T10:00:00Z',
    invoice_review_required: false,
    invoice_review_status: null,
    invoice_review_note: null,
    ...overrides,
  }
}

function makeCommission(overrides: Partial<CommissionRow>): CommissionRow {
  return {
    job_id: uuid(1),
    claim_id: uuid(2),
    organisation_id: uuid(3),
    organisation_name: 'Alpha GmbH',
    title: 'Workshop',
    status: 'accepted',
    pricing_model: 'commission',
    currency: 'EUR',
    gross_amount: 1000,
    gross_total_amount: 1000,
    platform_percent: 25,
    platform_total_amount: 250,
    lecturer_net_amount: 750,
    lecturer_net_total_amount: 750,
    lecturer_id: uuid(4),
    lecturer_name: 'Ada Beispiel',
    accepted_at: '2026-11-01T10:00:00Z',
    ...overrides,
  }
}

describe('finance-analytics-metrics', () => {
  it('computes MoM and YoY deltas, labels, and semantic tones accurately', () => {
    expect(computePeriodDelta(125, 100)).toEqual({
      current: 125,
      previous: 100,
      diff: 25,
      percent: 25,
    })
    expect(computePeriodDelta(100, 0)?.percent).toBeNull()
    expect(formatDeltaPercent(computePeriodDelta(112.5, 100))).toBe('+12,5 %')
    expect(formatDeltaPercent(computePeriodDelta(90, 100))).toBe('−10 %')
    expect(deltaTone(computePeriodDelta(110, 100))).toBe('mint')
    expect(deltaTone(computePeriodDelta(90, 100))).toBe('pink')
    expect(deltaTone(computePeriodDelta(100, 100))).toBe('blue')
    expect(deltaTone(computePeriodDelta(110, 100), false)).toBe('pink')

    const deltas = computeSeriesDeltas([
      { month: '2025-12-01', value: 1000 },
      { month: '2026-11-01', value: 1200 },
      { month: '2026-12-01', value: 1500 },
    ])
    expect(deltas.mom).toEqual({ current: 1500, previous: 1200, diff: 300, percent: 25 })
    expect(deltas.yoy).toEqual({ current: 1500, previous: 1000, diff: 500, percent: 50 })
  })

  it('computes financial ratios including margin, payout ratio, collection rate, net cashflow, and hourly rate', () => {
    const ratios = computeFinancialRatios({
      gross: 4000,
      lecturerNet: 3000,
      platformMargin: 1000,
      invoiced: 5000,
      paid: 4000,
      customerCash: 3500,
      lecturerCash: 2000,
      expenses: 250.5,
      totalAmount: 1800,
      totalMinutes: 900, // 15 hours
    })
    expect(ratios).toEqual({
      marginPercent: 25,
      payoutRatioPercent: 75,
      collectionRatePercent: 80,
      netCashflow: 1249.5,
      avgHourlyRate: 120,
    })

    const emptyRatios = computeFinancialRatios({ gross: 0, totalMinutes: 0 })
    expect(emptyRatios.marginPercent).toBeNull()
    expect(emptyRatios.payoutRatioPercent).toBeNull()
    expect(emptyRatios.avgHourlyRate).toBeNull()
    expect(emptyRatios.netCashflow).toBeNull()
  })

  it('summarizes FinanceOverview and AnalyticsReport series cleanly without mixing currencies', () => {
    const overview: FinanceOverview = {
      totals: [
        { currency: 'EUR', invoiced: '2000.00', paid: '1500.00', outstanding: '500.00' },
        { currency: 'USD', invoiced: '300.00', paid: '300.00', outstanding: '0.00' },
      ],
      months: [
        { currency: 'EUR', month: '2025-12', invoiced: '800.00', paid: '600.00', outstanding: '200.00' },
        { currency: 'EUR', month: '2026-11', invoiced: '1000.00', paid: '500.00', outstanding: '500.00' },
        { currency: 'EUR', month: '2026-12', invoiced: '1000.00', paid: '1000.00', outstanding: '0.00' },
      ],
    }
    const eurOverview = summarizeOverviewSeries(overview, 'EUR')!
    expect(eurOverview.collectionRatePercent).toBe(75)
    expect(eurOverview.momInvoiced?.percent).toBe(0)
    expect(eurOverview.yoyInvoiced?.percent).toBe(25)
    expect(eurOverview.momPaid?.percent).toBe(100)
    expect(summarizeOverviewSeries(overview, 'CHF')).toBeNull()

    const months: AnalyticsReport['months'] = [
      {
        month: '2026-11-01',
        history: true,
        forecast: false,
        past_assignments: 2,
        future_assignments: 0,
        past_minutes: 600,
        future_minutes: 0,
        open_positions: 0,
        currencies: {
          EUR: {
            past_net: 700,
            future_net: 0,
            past_gross: 1000,
            future_gross: 0,
            missing_gross: 0,
            known_platform_margin: 300,
            lecturer_cash: 700,
            customer_cash: 1000,
          },
          AUD: {
            past_net: 0,
            future_net: 0,
            past_gross: 0,
            future_gross: 0,
            missing_gross: 0,
            known_platform_margin: 0,
            lecturer_cash: 0,
            customer_cash: 0,
          },
        },
      },
      {
        month: '2026-12-01',
        history: true,
        forecast: true,
        past_assignments: 3,
        future_assignments: 1,
        past_minutes: 600,
        future_minutes: 0,
        open_positions: 1,
        currencies: {
          EUR: {
            past_net: 1400,
            future_net: 0,
            past_gross: 2000,
            future_gross: 0,
            missing_gross: 0,
            known_platform_margin: 600,
            lecturer_cash: 1000,
            customer_cash: 1500,
          },
          AUD: {
            past_net: 0,
            future_net: 0,
            past_gross: 0,
            future_gross: 0,
            missing_gross: 0,
            known_platform_margin: 0,
            lecturer_cash: 0,
            customer_cash: 0,
          },
        },
      },
    ]
    const summary = summarizeAnalyticsSeries(months, 'EUR', { expensesTotal: 100 })
    expect(summary.totalGross).toBe(3000)
    expect(summary.totalNet).toBe(2100)
    expect(summary.totalMargin).toBe(900)
    expect(summary.ratios.marginPercent).toBe(30)
    expect(summary.ratios.payoutRatioPercent).toBe(70)
    expect(summary.ratios.netCashflow).toBe(700) // 2500 - 1700 - 100
    expect(summary.ratios.avgHourlyRate).toBe(150) // 3000 / 20h
    expect(summary.momVolume?.percent).toBe(100)
    expect(summary.momMargin?.percent).toBe(100)
  })

  it('buckets overdue invoices accurately (0-30, 31-60, 61-90, 90+) and computes real DSO per currency', () => {
    const asOf = '2026-12-24'
    const invoices: FinanceInvoice[] = [
      makeInvoice({
        id: uuid(1),
        total_amount: 100,
        paid_amount: 0,
        issued_on: '2026-12-10',
        due_on: '2027-01-10',
      }),
      makeInvoice({
        id: uuid(2),
        total_amount: 200,
        paid_amount: 50,
        issued_on: '2026-11-10',
        due_on: '2026-12-10',
      }), // 14d overdue, open 150
      makeInvoice({
        id: uuid(3),
        total_amount: 300,
        paid_amount: 0,
        issued_on: '2026-10-10',
        due_on: '2026-11-10',
      }), // 44d overdue
      makeInvoice({
        id: uuid(4),
        total_amount: 400,
        paid_amount: 0,
        issued_on: '2026-09-26',
        due_on: '2026-10-10',
      }), // 75d overdue
      makeInvoice({
        id: uuid(5),
        total_amount: 500,
        paid_amount: 0,
        issued_on: '2026-07-01',
        due_on: '2026-08-01',
      }), // 145d overdue
      makeInvoice({
        id: uuid(6),
        status: 'paid',
        total_amount: 999,
        paid_amount: 999,
        issued_on: '2026-11-01',
        due_on: '2026-11-15',
      }),
      makeInvoice({
        id: uuid(7),
        status: 'cancelled',
        total_amount: 888,
        paid_amount: 0,
        issued_on: '2026-11-01',
        due_on: '2026-11-15',
      }),
      makeInvoice({
        id: uuid(8),
        currency: 'AUD',
        total_amount: 250,
        paid_amount: 0,
        issued_on: '2026-12-01',
        due_on: '2026-12-24',
      }), // 0d overdue -> 0-30
    ]

    const summaries = computeOverdueAgingAndDso(invoices, asOf, 90)
    expect(summaries.map((s) => s.currency)).toEqual(['AUD', 'EUR'])

    const eur = summaries[1]!
    expect(eur.openTotal).toBe(1450)
    expect(eur.openCount).toBe(5)
    expect(eur.overdueTotal).toBe(1350)
    expect(eur.overdueCount).toBe(4)
    expect(eur.buckets.map((b) => [b.key, b.amount, b.count])).toEqual([
      ['not_due', 100, 1],
      ['0-30', 150, 1],
      ['31-60', 300, 1],
      ['61-90', 400, 1],
      ['90+', 500, 1],
    ])
    // Sales inside 90d window (since 2026-09-26): 100 + 200 + 300 + 400 + 999 = 1999 (excluding cancelled 888 & old 500)
    expect(eur.dsoDays).toBe(65.3)

    const aud = summaries[0]!
    expect(aud.overdueTotal).toBe(250)
    expect(aud.buckets.find((b) => b.key === '0-30')?.count).toBe(1)
    expect(aud.dsoDays).toBe(90)
  })

  it('computes unbilled backlog split into ready, review, and expected per currency', () => {
    const asOfMs = Date.parse('2026-12-24T12:00:00Z')
    const earnings: Earning[] = [
      makeEarning({ claim_id: uuid(1), total_amount: 400, invoice_eligible_at: '2026-12-01T00:00:00Z' }),
      makeEarning({ claim_id: uuid(2), total_amount: 300, stage: 'review', invoice_review_required: true }),
      makeEarning({
        claim_id: uuid(3),
        total_amount: 200,
        stage: 'expected',
        invoice_eligible_at: '2027-01-15T00:00:00Z',
      }),
      makeEarning({ claim_id: uuid(4), total_amount: 999, stage: 'paid', invoice_id: uuid(99) }),
      makeEarning({
        claim_id: uuid(5),
        total_amount: 150,
        currency: 'CHF',
        invoice_eligible_at: '2026-12-10T00:00:00Z',
      }),
    ]
    const backlog = computeUnbilledBacklog(earnings, asOfMs)
    expect(backlog).toEqual([
      {
        currency: 'CHF',
        total: 150,
        count: 1,
        readyToBill: 150,
        readyCount: 1,
        inReview: 0,
        inReviewCount: 0,
        expected: 0,
        expectedCount: 0,
      },
      {
        currency: 'EUR',
        total: 900,
        count: 3,
        readyToBill: 400,
        readyCount: 1,
        inReview: 300,
        inReviewCount: 1,
        expected: 200,
        expectedCount: 1,
      },
    ])
  })

  it('computes top companies and top lecturers sorted by revenue for one currency', () => {
    const rows: CommissionRow[] = [
      makeCommission({
        job_id: uuid(1),
        organisation_id: uuid(10),
        organisation_name: 'Alpha GmbH',
        lecturer_id: uuid(20),
        lecturer_name: 'Ada Beispiel',
        gross_total_amount: 1000,
        lecturer_net_total_amount: 750,
        platform_total_amount: 250,
      }),
      makeCommission({
        job_id: uuid(2),
        organisation_id: uuid(11),
        organisation_name: 'Beta AG',
        lecturer_id: uuid(21),
        lecturer_name: 'Ben Muster',
        gross_total_amount: 3000,
        lecturer_net_total_amount: 2100,
        platform_total_amount: 900,
      }),
      makeCommission({
        job_id: uuid(3),
        claim_id: null,
        organisation_id: uuid(10),
        organisation_name: 'Alpha GmbH',
        lecturer_id: null,
        lecturer_name: null,
        gross_total_amount: 500,
        lecturer_net_total_amount: null,
        platform_total_amount: null,
      }),
      makeCommission({
        job_id: uuid(4),
        currency: 'USD',
        organisation_id: uuid(12),
        organisation_name: 'Dollar Corp',
        gross_total_amount: 9999,
      }),
    ]
    const top = computeTopBreakdowns(rows, 'EUR', 2)
    expect(top.companies.map((c) => [c.name, c.gross, c.count, c.sharePercent])).toEqual([
      ['Beta AG', 3000, 1, 66.7],
      ['Alpha GmbH', 1500, 2, 33.3],
    ])
    expect(top.lecturers.map((l) => [l.name, l.net, l.sharePercent])).toEqual([
      ['Ben Muster', 2100, 75],
      ['Ada Beispiel', 750, 25],
    ])
  })
})
