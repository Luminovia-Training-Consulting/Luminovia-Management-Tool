import { z } from 'zod'
import { currencyCodes } from '../../shared/courses/currencies'
import { exactCents } from '../../shared/finance/exact-money'
import type { ScopedRpc } from './scoped-rpc'

type CommissionRpc = {
  (name: 'job_commission_report', args: { p_job_id: string }): Promise<unknown>
  (name: 'commission_report_snapshot', args: { p_organisation_id: string | null }): Promise<unknown>
}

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
export async function readCommission(
  rpc: ScopedRpc | CommissionRpc,
  filter: { job: string } | { organisation: string | null },
): Promise<CommissionRow[]> {
  const data =
    'job' in filter
      ? await rpc('job_commission_report', { p_job_id: z.uuid().parse(filter.job) })
      : await rpc('commission_report_snapshot', {
          p_organisation_id: z.uuid().nullable().parse(filter.organisation),
        })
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
