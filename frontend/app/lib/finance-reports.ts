import { z } from 'zod'
import { analyticsUntil } from '../../shared/finance/period'
import { financeCurrencies } from './finance'
import {
  analyticsAccessSchema,
  analyticsReportSchema,
  learningAnalyticsAccessSchema,
  learningAnalyticsReportSchema,
  learningReportStatus,
} from './finance-report-schema'
import type { FinanceScope, FinanceRequest } from './finance-routes'

export function reportUntil(from: string, through: string) {
  return analyticsUntil({ from, through })
}
export function reportOrganisations(scope: FinanceScope, learning: boolean, data: unknown) {
  const access = (learning ? learningAnalyticsAccessSchema : analyticsAccessSchema).parse(data)
  const orgs = access.organisations.filter((org) => (scope === 'company' ? org.company : scope === 'staff'))
  if (scope === 'company' ? !orgs.length : !access[scope])
    throw Object.assign(new Error('report_scope'), { status: 403 })
  return orgs.map(({ id, name }) => ({ id, name }))
}
export async function fetchReport(
  request: FinanceRequest,
  scope: FinanceScope,
  learning: boolean,
  orgIds: string[],
  filter: { from: string; through: string; organisation: string; status: string; search: string },
  page = 1,
) {
  const until = reportUntil(filter.from, filter.through)
  if (
    !until ||
    (scope === 'company' && !filter.organisation) ||
    (filter.organisation && (scope === 'personal' || !orgIds.includes(filter.organisation)))
  )
    throw new Error('report_filters')
  const args = {
    p_scope: scope,
    p_from: filter.from,
    p_until: until,
    p_organisation_id: filter.organisation || null,
  }
  if (learning) {
    const report = learningAnalyticsReportSchema.parse(
      await request('learning_analytics_report', {
        ...args,
        p_status: learningReportStatus.parse(filter.status),
        p_search: z.string().trim().max(100).parse(filter.search),
        p_page: z.number().int().positive().parse(page),
      }),
    )
    if (scope === 'company' && report.assessment) throw new Error('unexpected_company_assessment_report')
    return { learning: report }
  }
  const report = analyticsReportSchema.parse(await request('analytics_report', args))
  // Match the native projection even for actors who also have staff permissions.
  for (const month of report.months) {
    if (scope !== 'staff' && month.open_positions !== null) throw new Error('analytics_scope')
    for (const entry of Object.values(month.currencies)) {
      if (!entry) continue
      if (
        (scope !== 'staff' && entry.known_platform_margin != null) ||
        (scope === 'company' &&
          (entry.lecturer_cash !== null || entry.past_net !== null || entry.future_net !== null)) ||
        (scope === 'personal' &&
          (entry.customer_cash !== null ||
            entry.past_gross !== null ||
            entry.future_gross !== null ||
            entry.missing_gross !== null))
      )
        throw new Error('analytics_scope')
    }
  }
  return { analytics: report }
}

// One company has at most twelve local months for each supported currency,
// below the Rust window's default page size of 1000 rows.
const spendingSchema = z
  .array(
    z.strictObject({
      organisation_id: z.uuid(),
      organisation_name: z.string(),
      time_zone: z.string(),
      currency: z.enum(financeCurrencies),
      month_start: z.iso.date().refine((day) => day.endsWith('-01')),
      gross_amount: z.number().nonnegative(),
      claim_count: z.number().int().nonnegative(),
    }),
  )
  .max(12 * financeCurrencies.length)
export async function companySpending(request: FinanceRequest, selected: string) {
  const companies = reportOrganisations('company', false, await request('analytics_access'))
  const id = selected || companies[0]!.id
  if (!companies.some((item) => item.id === id))
    throw Object.assign(new Error('company_scope'), { status: 403 })
  const rows = spendingSchema.parse(
    await request('company_monthly_spending_window', {
      p_organisation_id: id,
      p_as_of: new Date().toISOString(),
    }),
  )
  if (
    rows.some((row) => row.organisation_id !== id) ||
    new Set(rows.map((row) => row.month_start + row.currency)).size !== rows.length
  )
    throw new Error('company_scope')
  return { companies, id, rows }
}
