import { z } from 'zod'
import { currencyCodes } from '../../shared/courses/currencies'
import { exactCents } from '../../shared/finance/exact-money'
import type { FinanceRequest } from './finance-routes'
import type { ScopedRpc } from './scoped-rpc'

const amount = z
  .number()
  .refine((value) => exactCents(value) !== null)
  .nullable()
const row = z.object({
  job_id: z.uuid(),
  claim_id: z.uuid().nullable(),
  organisation_id: z.uuid().nullable(),
  organisation_name: z.string().nullable(),
  title: z.string(),
  status: z.string(),
  pricing_model: z.enum(['commission', 'legacy_net']),
  currency: z.enum(currencyCodes),
  gross_amount: amount,
  gross_total_amount: amount,
  platform_percent: z.number().nullish(),
  platform_total_amount: amount,
  lecturer_net_amount: amount,
  lecturer_net_total_amount: amount,
  lecturer_id: z.uuid().nullable(),
  lecturer_name: z.string().nullable(),
  accepted_at: z.iso.datetime({ offset: true }).nullable(),
  capacity: z.number().int().positive().optional(),
})
export type CommissionRow = z.infer<typeof row>

function parseCommission(
  data: unknown,
  filter: { job: string } | { organisation: string | null },
): CommissionRow[] {
  const rows = z.array(row).parse(data)
  const seen = new Set<string>()
  for (const item of rows) {
    const key = item.job_id + '/' + (item.claim_id ?? 'open')
    if (
      seen.has(key) ||
      ('job' in filter
        ? item.job_id !== filter.job
        : filter.organisation !== null && item.organisation_id !== filter.organisation)
    )
      throw new Error('commission_scope')
    seen.add(key)
  }
  return rows
}

export async function readCommission(
  rpc: ScopedRpc,
  filter: { job: string } | { organisation: string | null },
): Promise<CommissionRow[]> {
  const data =
    'job' in filter
      ? await rpc('job_commission_report', { p_job_id: z.uuid().parse(filter.job) })
      : await rpc('commission_report_snapshot', {
          p_organisation_id: z.uuid().nullable().parse(filter.organisation),
        })
  return parseCommission(data, filter)
}

export async function readCommissionSnapshot(
  rpc: FinanceRequest,
  organisation: string | null,
): Promise<CommissionRow[]> {
  const data = await rpc('commission_report_snapshot', {
    p_organisation_id: z.uuid().nullable().parse(organisation),
  })
  return parseCommission(data, { organisation })
}
