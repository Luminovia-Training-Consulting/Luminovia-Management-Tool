import { it, expect, vi } from 'vitest'
import { readPersonalMonth } from '../app/lib/dashboard-month'
const now = Date.parse('2027-02-28T23:10:00Z')
const access = { personal: true, staff: true, time_zone: 'Europe/Berlin', organisations: [] }
const cash = {
  past_net: 0,
  future_net: 0,
  lecturer_cash: 0,
  customer_cash: null,
  past_gross: null,
  future_gross: null,
  missing_gross: null,
}
const month = {
  month: '2027-03-01',
  history: true,
  forecast: true,
  past_assignments: 1,
  future_assignments: 1,
  past_minutes: 90,
  future_minutes: 210,
  open_positions: null,
  currencies: {
    EUR: { ...cash, future_net: 200, lecturer_cash: 125 },
    AUD: cash,
    CHF: { ...cash, lecturer_cash: -65, future_net: null },
  },
}
const report = { time_zone: access.time_zone, can_model_pipeline: false, months: [month] }
it('reads only the local month and preserves refunds, currencies and withheld amounts', async () => {
  const rpc = vi.fn().mockResolvedValueOnce(access).mockResolvedValueOnce(report)
  const view = await readPersonalMonth(rpc, now)
  expect(rpc.mock.calls).toEqual([
    ['analytics_access', {}],
    [
      'analytics_report',
      { p_scope: 'personal', p_organisation_id: null, p_from: '2027-03-01', p_until: '2027-04-01' },
    ],
  ])
  expect(view.hours).toBe(5)
  expect(view.amounts).toEqual([
    { code: 'EUR', forecast: 200, paid: 125, earned: 0 },
    { code: 'CHF', forecast: null, paid: -65, earned: 0 },
  ])
})
it('fails closed on report scope or month mismatch and skips access denied reads', async () => {
  const denied = vi.fn().mockResolvedValue({ ...access, personal: false })
  await expect(readPersonalMonth(denied, now)).rejects.toThrow('denied')
  expect(denied).toHaveBeenCalledTimes(1)
  for (const data of [
    { ...report, months: [month, month] },
    { ...report, months: [{ ...month, month: '2027-02-01' }] },
    { ...report, time_zone: 'UTC' },
    { ...report, months: [{ ...month, open_positions: 25 }] },
  ]) {
    const rpc = vi.fn().mockResolvedValueOnce(access).mockResolvedValueOnce(data)
    await expect(readPersonalMonth(rpc, now)).rejects.toThrow()
  }
})
