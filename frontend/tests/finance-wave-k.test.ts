// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import FinanceAnalyticsCharts from '../app/components/organisms/FinanceAnalyticsCharts.vue'
import FinanceTotals from '../app/components/organisms/FinanceTotals.vue'
import type { AnalyticsReport } from '../app/lib/finance-report-schema'
import type { FinanceOverview } from '../app/lib/finance'
import { exactCents } from '../shared/finance/exact-money'

const emptyMoney = {
  past_net: null,
  future_net: null,
  past_gross: null,
  future_gross: null,
  missing_gross: null,
  known_platform_margin: null,
  lecturer_cash: null,
  customer_cash: null,
}

describe('Wave K finance component regressions', () => {
  it('shows company gross and customer cash metrics while hiding null lecturer net metrics', () => {
    const months: AnalyticsReport['months'] = [
      {
        month: '2026-10-01',
        history: true,
        forecast: false,
        past_assignments: 2,
        future_assignments: 0,
        past_minutes: 480,
        future_minutes: 0,
        open_positions: 1,
        currencies: {
          EUR: {
            ...emptyMoney,
            past_gross: 2400,
            customer_cash: 1500,
          },
          AUD: emptyMoney,
        },
      },
      {
        month: '2026-11-01',
        history: false,
        forecast: true,
        past_assignments: 0,
        future_assignments: 1,
        past_minutes: 0,
        future_minutes: 240,
        open_positions: 0,
        currencies: {
          EUR: {
            ...emptyMoney,
            future_gross: 1200,
          },
          AUD: emptyMoney,
        },
      },
    ]
    const wrapper = mount(FinanceAnalyticsCharts, {
      props: {
        months,
        currency: 'EUR',
        scope: 'company',
      },
    })
    const text = wrapper.text()
    expect(text).toContain('Auftragswert bisher')
    expect(text).toContain('Auftragswert geplant')
    expect(text).toContain('Kundenzahlungen')
    expect(text).not.toContain('Honorar bisher')
    expect(text).not.toContain('Bekannte Marge')
  })

  it('rounds negative currency totals accurately and avoids negative collection rates', () => {
    expect(exactCents(-12.34)).toBe(-1234)
    expect(exactCents(-0.05)).toBe(-5)
    const overview: FinanceOverview = {
      totals: [
        {
          currency: 'EUR',
          invoiced: '-120.55',
          paid: '-20.10',
          outstanding: '-100.45',
        },
      ],
      months: [
        {
          month: '2026-10',
          currency: 'EUR',
          invoiced: '-120.55',
          paid: '-20.10',
          outstanding: '-100.45',
        },
      ],
    }
    const wrapper = mount(FinanceTotals, { props: { overview } })
    const text = wrapper.text()
    expect(text).toContain('-120,55')
    expect(text).toContain('-100,45')
    expect(text).not.toContain('NaN')
    expect(text).not.toContain('-%')
  })
})
