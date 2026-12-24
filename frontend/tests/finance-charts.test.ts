import { describe, expect, it } from 'vitest'
import {
  barRects,
  compactNumber,
  cumulative,
  donutSlices,
  linePath,
  linePoints,
  monthLabel,
  niceBounds,
  niceMax,
  seriesMax,
  seriesMin,
  sumKnown,
} from '../app/lib/finance-charts'

describe('finance chart math', () => {
  it('rounds maxima to readable axis ends', () => {
    expect(niceMax(0)).toBe(1)
    expect(niceMax(Number.NaN)).toBe(1)
    expect(niceMax(7)).toBe(10)
    expect(niceMax(1234)).toBe(2000)
    expect(niceMax(2200)).toBe(2500)
    expect(niceMax(100)).toBe(100)
    expect(niceMax(0.3)).toBeCloseTo(0.5)
  })

  it('accumulates while keeping unknown months', () => {
    expect(cumulative([10, null, 5.5, 0.25])).toEqual([10, 10, 15.5, 15.75])
    expect(sumKnown([1.1, null, 2.2, undefined])).toBe(3.3)
    expect(seriesMax([{ key: 'a', label: 'a', values: [1, null, 9] }])).toBe(9)
  })

  it('lays out grouped bars inside their slots', () => {
    const rects = barRects(
      [
        { key: 'a', label: 'A', values: [10, 0] },
        { key: 'b', label: 'B', values: [5, 20] },
      ],
      2,
      20,
    )
    expect(rects).toHaveLength(3)
    const first = rects.find((rect) => rect.series === 0 && rect.index === 0)!
    expect(first.height).toBe(25)
    expect(first.y).toBe(25)
    expect(rects.every((rect) => rect.x >= 0 && rect.x + rect.width <= 100)).toBe(true)
    expect(barRects([], 2, 10)).toEqual([])
    expect(barRects([{ key: 'a', label: 'A', values: [1] }], 1, 0)).toEqual([])
  })

  it('computes negative bounds and places negative bars below zero baseline', () => {
    const series = [
      { key: 'a', label: 'A', values: [-120, 80, null] },
      { key: 'b', label: 'B', values: [-10, 0, 40] },
    ]
    expect(seriesMin(series)).toBe(-120)
    expect(niceBounds(-120, 80)).toEqual({ min: -200, max: 100 })
    expect(niceBounds(-120, 0)).toEqual({ min: -200, max: 0 })
    expect(niceBounds(0, 0)).toEqual({ min: 0, max: 1 })
    const rects = barRects(series, 3, 100, 100, 50, -200)
    const negBar = rects.find((r) => r.series === 0 && r.index === 0)!
    const posBar = rects.find((r) => r.series === 0 && r.index === 1)!
    // Zero line sits at (100 / 300) * 50 = 16.67.
    expect(negBar.y).toBeCloseTo(16.67, 1)
    expect(negBar.height).toBeCloseTo(20, 1)
    expect(posBar.y + posBar.height).toBeCloseTo(16.67, 1)
  })

  it('builds line paths with gaps', () => {
    const points = linePoints([0, 5, null, 10], 10)
    expect(points[0]).toEqual({ x: 0, y: 50 })
    expect(points[2]).toBeNull()
    expect(points[3]).toEqual({ x: 100, y: 0 })
    expect(linePath(points)).toBe('M0 50L33.33 25M100 0')
    expect(linePoints([4], 8)[0]).toEqual({ x: 50, y: 25 })
    expect(linePath([])).toBe('')
  })

  it('splits donuts proportionally', () => {
    const slices = donutSlices([
      { label: 'a', value: 1 },
      { label: 'b', value: 3 },
      { label: 'c', value: 0 },
    ])
    expect(slices.map((slice) => slice.dash)).toEqual([25, 75])
    expect(slices[1]!.offset).toBe(25)
    expect(donutSlices([{ label: 'z', value: 0 }])).toEqual([])
  })

  it('formats labels', () => {
    expect(compactNumber(999)).toBe('999')
    expect(compactNumber(1500)).toBe('1,5k')
    expect(compactNumber(2_000_000)).toBe('2 Mio.')
    expect(monthLabel('2026-03-01')).toBe("Mär '26")
  })
})

import { DateTime } from 'luxon'
import { lecturerCurrencies, lecturerMonthValues, lecturerPeriod } from '../app/lib/finance-lecturer'
describe('lecturer period and monthly series', () => {
  const now = DateTime.fromISO('2026-05-17', { zone: 'UTC' })
  it('computes inclusive presets', () => {
    expect(lecturerPeriod('year', now)).toEqual({ from: '2026-01-01', through: '2026-12-31' })
    expect(lecturerPeriod('previousYear', now)).toEqual({ from: '2025-01-01', through: '2025-12-31' })
    expect(lecturerPeriod('rolling', now)).toEqual({ from: '2025-06-01', through: '2026-05-31' })
    expect(lecturerPeriod('quarter', now)).toEqual({ from: '2026-04-01', through: '2026-06-30' })
    expect(lecturerPeriod('previousMonth', now)).toEqual({ from: '2026-04-01', through: '2026-04-30' })
  })
  it('extracts per-currency monthly values', () => {
    const months = [
      { month: '2026-01-01', currencies: [{ currency: 'EUR', paid: '10.50' }] },
      { month: '2026-02-01', currencies: [{ currency: 'AUD', paid: '3' }] },
    ]
    expect(lecturerCurrencies(months)).toEqual(['EUR', 'AUD'])
    expect(lecturerMonthValues(months, 'EUR', 'paid')).toEqual([10.5, 0])
  })
})

import {
  barSlotBounds,
  commissionBreakdownSeries,
  commissionTotalsByCurrency,
  earningTrend,
  endOfMonthIso,
  filterCommissionRows,
  linePointX,
  parseScenarioExtra,
  personalIncomeScenario,
  xAxisTickIndices,
} from '../app/lib/finance-charts'
describe('earning trend', () => {
  it('groups fees by eligibility month and currency', () => {
    const rows = [
      { currency: 'EUR', total_amount: 100, stage: 'paid', invoice_eligible_at: '2026-02-03T10:00:00Z' },
      { currency: 'EUR', total_amount: 50.5, stage: 'expected', invoice_eligible_at: '2026-02-20T10:00:00Z' },
      { currency: 'EUR', total_amount: 10, stage: 'paid', invoice_eligible_at: '2026-01-05T10:00:00Z' },
      { currency: 'AUD', total_amount: 99, stage: 'paid', invoice_eligible_at: '2026-01-05T10:00:00Z' },
      { currency: 'EUR', total_amount: 5, stage: 'paid', invoice_eligible_at: 'infinity' },
      { currency: 'EUR', total_amount: 7, stage: 'paid', invoice_eligible_at: null },
    ]
    expect(earningTrend(rows, 'EUR')).toEqual({
      months: ['2026-01-01', '2026-02-01'],
      all: [10, 150.5],
      paid: [10, 100],
    })
    expect(earningTrend([], 'EUR').months).toEqual([])
  })
})

describe('chart axis ticks and interaction geometry', () => {
  it('distributes x-axis ticks including first and last indices', () => {
    expect(xAxisTickIndices(0)).toEqual([])
    expect(xAxisTickIndices(1)).toEqual([0])
    expect(xAxisTickIndices(4, 6)).toEqual([0, 1, 2, 3])
    expect(xAxisTickIndices(12, 6)).toEqual([0, 2, 4, 7, 9, 11])
    expect(xAxisTickIndices(24, 5)).toEqual([0, 6, 12, 17, 23])
  })

  it('computes slot bounds and line point x coordinates', () => {
    expect(barSlotBounds(0, 0)).toEqual({ x: 0, width: 0 })
    expect(barSlotBounds(4, 1)).toEqual({ x: 25, width: 25 })
    expect(linePointX(1, 0)).toBe(50)
    expect(linePointX(5, 2)).toBe(50)
    expect(linePointX(5, 4)).toBe(100)
  })
})

describe('personal income scenario', () => {
  it('validates monthly extra income bounds and decimals', () => {
    expect(parseScenarioExtra('')).toEqual({ valid: true, amount: 0 })
    expect(parseScenarioExtra('250,5')).toEqual({ valid: true, amount: 250.5 })
    expect(parseScenarioExtra('1000000')).toEqual({ valid: true, amount: 1_000_000 })
    expect(parseScenarioExtra('1000000.01').valid).toBe(false)
    expect(parseScenarioExtra('-10').valid).toBe(false)
    expect(parseScenarioExtra('12.345').valid).toBe(false)
    expect(parseScenarioExtra('abc').valid).toBe(false)
  })

  it('computes leap-year-aware end-of-month ISO dates', () => {
    expect(endOfMonthIso('2026-02-01')).toBe('2026-02-28')
    expect(endOfMonthIso('2028-02-01')).toBe('2028-02-29')
    expect(endOfMonthIso('2026-12-01')).toBe('2026-12-31')
    expect(endOfMonthIso('invalid')).toBe('')
  })

  it('applies extra monthly net only to complete future months inside the period', () => {
    const months = [
      { month: '2026-11-01', forecast: false, currencies: { EUR: { future_net: 100 } } },
      { month: '2026-12-01', forecast: true, currencies: { EUR: { future_net: 200 } } },
      { month: '2027-01-01', forecast: true, currencies: { EUR: { future_net: 300.1 } } },
      { month: '2027-02-01', forecast: true, currencies: { EUR: { future_net: null } } },
      { month: '2027-03-01', forecast: true, currencies: { EUR: { future_net: 400 } } },
    ]
    const result = personalIncomeScenario({
      months,
      currency: 'EUR',
      extraRaw: '150.25',
      periodFrom: '2026-12-01',
      periodThrough: '2027-03-15',
      today: '2026-12-23',
    })
    expect(result.months).toEqual(['2026-12-01', '2027-01-01', '2027-02-01', '2027-03-01'])
    expect(result.eligible).toEqual([false, true, true, false])
    expect(result.hasEligibleMonth).toBe(true)
    expect(result.hasForecast).toBe(true)
    expect(result.confirmed).toEqual([200, 300.1, null, 400])
    expect(result.extra).toEqual([0, 150.25, 150.25, 0])
    expect(result.estimate).toEqual([200, 450.35, null, 400])
    expect(result.confirmedTotal).toBe(900.1)
    expect(result.extraTotal).toBe(300.5)
    expect(result.estimateTotal).toBe(1050.35)
  })

  it('marks extra and estimate null when input is invalid', () => {
    const result = personalIncomeScenario({
      months: [{ month: '2027-01-01', forecast: true, currencies: { EUR: { future_net: 500 } } }],
      currency: 'EUR',
      extraRaw: '2000000',
      periodFrom: '2027-01-01',
      periodThrough: '2027-01-31',
      today: '2026-12-23',
    })
    expect(result.valid).toBe(false)
    expect(result.extra).toEqual([null])
    expect(result.estimate).toEqual([null])
    expect(result.extraTotal).toBeNull()
    expect(result.estimateTotal).toBeNull()
    expect(result.confirmedTotal).toBe(500)
  })
})

describe('commission revenue report helpers', () => {
  const sampleRows = [
    {
      claim_id: 'c1',
      organisation_name: 'Alpha GmbH',
      title: 'TypeScript Workshop',
      status: 'accepted',
      currency: 'EUR',
      gross_total_amount: 1200.5,
      platform_total_amount: 300.1,
      lecturer_net_total_amount: 900.4,
      lecturer_name: 'Erika Muster',
    },
    {
      claim_id: null,
      organisation_name: 'Alpha GmbH',
      title: 'Rust Grundlagen',
      status: 'open',
      currency: 'EUR',
      gross_total_amount: null,
      platform_total_amount: null,
      lecturer_net_total_amount: 800,
      lecturer_name: null,
    },
    {
      claim_id: 'c2',
      organisation_name: 'Beta AG',
      title: 'Security Audit',
      status: 'completed',
      currency: 'AUD',
      gross_total_amount: 2000,
      platform_total_amount: 500,
      lecturer_net_total_amount: 1500,
      lecturer_name: 'Max Beispiel',
    },
  ]

  it('filters by search text, confirmation state, and currency', () => {
    expect(filterCommissionRows(sampleRows, { search: '', status: 'all', currency: '' })).toHaveLength(3)
    expect(filterCommissionRows(sampleRows, { search: '', status: 'confirmed', currency: '' })).toHaveLength(
      2,
    )
    expect(filterCommissionRows(sampleRows, { search: '', status: 'open', currency: '' })).toHaveLength(1)
    expect(
      filterCommissionRows(sampleRows, { search: 'erika', status: 'all', currency: 'EUR' }),
    ).toHaveLength(1)
    expect(filterCommissionRows(sampleRows, { search: 'rust', status: 'confirmed', currency: '' })).toEqual(
      [],
    )
  })

  it('aggregates currency totals separately and counts missing prices', () => {
    expect(commissionTotalsByCurrency(sampleRows)).toEqual([
      {
        currency: 'EUR',
        gross: 1200.5,
        lecturerNet: 1700.4,
        platform: 300.1,
        missingGross: 1,
        missingNet: 0,
        missingPlatform: 1,
        confirmedCount: 1,
        openCount: 1,
        count: 2,
      },
      {
        currency: 'AUD',
        gross: 2000,
        lecturerNet: 1500,
        platform: 500,
        missingGross: 0,
        missingNet: 0,
        missingPlatform: 0,
        confirmedCount: 1,
        openCount: 0,
        count: 1,
      },
    ])
  })

  it('groups breakdown by confirmation state for a single organisation and collapses overflow orgs', () => {
    const singleOrg = commissionBreakdownSeries(sampleRows, 'EUR')
    expect(singleOrg.labels).toEqual(['Bestätigt', 'Unbesetzt'])
    expect(singleOrg.series[0]?.values).toEqual([1200.5, null])
    expect(singleOrg.series[1]?.values).toEqual([900.4, 800])

    const manyOrgs = ['Org A', 'Org B', 'Org C', 'Org D'].map((org, idx) => ({
      claim_id: 'c' + idx,
      organisation_name: org,
      title: 'Course ' + idx,
      status: 'accepted',
      currency: 'EUR',
      gross_total_amount: (4 - idx) * 100,
      platform_total_amount: (4 - idx) * 20,
      lecturer_net_total_amount: (4 - idx) * 80,
      lecturer_name: 'Lecturer',
    }))
    const grouped = commissionBreakdownSeries(manyOrgs, 'EUR', 3)
    expect(grouped.labels).toEqual(['Org A', 'Org B', 'Weitere'])
    expect(grouped.series[0]?.values).toEqual([400, 300, 300])
  })
})
