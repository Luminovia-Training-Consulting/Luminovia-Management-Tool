import { DateTime } from 'luxon'
import type { ScopedRpc } from './scoped-rpc'
import { analyticsAccessSchema } from './finance-report-schema'
import { fetchReport } from './finance-reports'
import { financeCurrencies } from './finance'

// Scope is resolved again when this private disclosure is opened. No multi-year ledger
// or other currency conversion is required to show the current, local reporting month.
export async function readPersonalMonth(request: ScopedRpc, now = Date.now()) {
  const access = analyticsAccessSchema.parse(await request('analytics_access', {}))
  if (!access.personal) throw new Error('denied')
  const zone = access.time_zone || 'Europe/Berlin'
  const month = DateTime.fromMillis(now, { zone }).startOf('month')
  const from = month.toISODate()
  const through = month.endOf('month').toISODate()
  if (!from || !through) throw new Error('report_zone')
  const { analytics } = await fetchReport((name, args = {}) => request(name, args), 'personal', false, [], {
    from,
    through,
    organisation: '',
    status: '',
    search: '',
  })
  const row = analytics?.months[0]
  if (!row || row.month !== from || analytics?.months.length !== 1 || analytics.time_zone !== zone)
    throw new Error('report_month')
  const amounts = financeCurrencies.flatMap((code) => {
    const money = row.currencies[code]
    if (!money || (!money.lecturer_cash && !money.future_net && !money.past_net)) return []
    return [{ code, paid: money.lecturer_cash, forecast: money.future_net, earned: money.past_net }]
  })
  return {
    label: month.setLocale('de').toFormat('LLLL yyyy'),
    zone,
    hours: (row.past_minutes + row.future_minutes) / 60,
    amounts,
  }
}
export type PersonalMonth = Awaited<ReturnType<typeof readPersonalMonth>>
