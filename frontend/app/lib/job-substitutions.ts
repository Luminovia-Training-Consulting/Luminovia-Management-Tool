import { z } from 'zod'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { financeCurrencies, money } from './finance'
import { jobTime } from './jobs'
import { sessionRequest } from './order-request'
import { assertCurrent } from './portal-setup'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })

export const substitutionQuoteSchema = z.object({
  title: z.string().optional().default(''),
  customer_name: z.string().optional().default(''),
  location: z.string().optional().default(''),
  time_zone: z.string().optional().default(''),
  delivery_type: z.string().optional().default(''),
  amount: z.number().nonnegative().nullable().optional().default(null),
  total_amount: z.number().nonnegative().nullable().optional().default(null),
  currency: z.string().nullable().optional().default(null),
  rate_unit: z.string().nullable().optional().default(null),
  terms: z.string().nullable().optional().default(null),
  terms_version: z.number().int().nullable().optional().default(null),
  requires_contract: z.boolean().optional().default(false),
  sessions: z
    .array(z.object({ starts_at: instant, ends_at: instant }))
    .optional()
    .default([]),
})

export const jobSubstitutionSchema = z.object({
  id: uuid,
  job_id: uuid,
  original_claim_id: uuid,
  target_user_id: uuid,
  target_name: z.string(),
  proposer_name: z.string(),
  reason: z.string(),
  status: z.string(),
  quote_hash: z.string().nullable(),
  created_at: instant,
  expires_at: instant,
  accepted_claim_id: uuid.nullable(),
  can_accept: z.boolean(),
  can_withdraw: z.boolean(),
  quote: substitutionQuoteSchema,
})

export type JobSubstitution = z.infer<typeof jobSubstitutionSchema>

export const substitutionStatusLabels: Record<string, string> = {
  pending: 'Offen',
  accepting: 'Wird übernommen',
  accepted: 'Angenommen',
  declined: 'Abgelehnt',
  withdrawn: 'Zurückgezogen',
  expired: 'Abgelaufen',
}

export const substitutionRateLabels: Record<string, string> = {
  fixed_total: 'Pauschal',
  per_day: 'Pro Tag',
  per_hour: 'Pro Stunde',
  per_teaching_unit: 'Pro Unterrichtseinheit',
}

export function substitutionStatusLabel(status: string): string {
  return Object.hasOwn(substitutionStatusLabels, status) ? substitutionStatusLabels[status]! : status
}

export function substitutionStatusVariant(
  status: string,
): 'warning' | 'success' | 'destructive' | 'secondary' | 'info' {
  if (status === 'accepted') return 'success'
  if (status === 'declined') return 'destructive'
  if (status === 'pending') return 'warning'
  if (status === 'accepting') return 'info'
  return 'secondary'
}

export function formatSubstitutionAmount(
  amount: number | null,
  currency: string | null,
  rateUnit: string | null,
): string | null {
  if (amount === null || !currency) return null
  const parsedCurrency = z.enum(financeCurrencies).safeParse(currency)
  if (!parsedCurrency.success) return null
  const formatted = money(amount, parsedCurrency.data)
  if (rateUnit && Object.hasOwn(substitutionRateLabels, rateUnit)) {
    return `${formatted} (${substitutionRateLabels[rateUnit]})`
  }
  return formatted
}

export function formatSubstitutionTime(zone: string, start: string, end?: string): string {
  const fallbackZone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin'
  try {
    return jobTime(zone || fallbackZone, start, end)
  } catch {
    return jobTime(fallbackZone, start, end)
  }
}

export async function loadJobSubstitutions(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
  jobId: string | null = null,
): Promise<JobSubstitution[]> {
  await assertCurrent(client, session)
  const parsedJob = jobId === null ? null : uuid.parse(jobId)
  const data = await sessionRequest(client, session, 'job_substitutions', { p_job_id: parsedJob }, signal)
  return z.array(jobSubstitutionSchema).parse(data)
}
