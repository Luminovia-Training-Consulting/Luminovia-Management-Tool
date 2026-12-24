import type {
  SetJobCommissionDailyInput,
  SetJobCommissionFixedTotalInput,
  SetJobCommissionInput,
} from '../../shared/generated/rust'
import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
import { readCommission } from './commission-report'
import { readJobLifecycleRaw } from './job-staffing'
import type { JobDetail } from './jobs'
import { fetchPortalQuery, invalidatePortalQueries } from './query-client'

export type { SetJobCommissionDailyInput, SetJobCommissionFixedTotalInput, SetJobCommissionInput }
import {
  countTeachingDays,
  scheduledRateQuote,
  rateTotalAtSavedQuantity,
} from '../../shared/courses/scheduled-rate'
import { templateTeachingUnitMinutes } from '../../shared/courses/course-building-block-schema'
import { parseCourseCommission, splitFee, fixedDailyPlatformSplit } from '../../shared/finance/commission'
import { parseInvoiceAmountCents } from '../../shared/finance/invoice-input'
const percent = z.number().min(0).max(100).nullish()
const amount = z.number().nonnegative().max(9999999999.99).nullish()
const defaults = {
  regular_lecturer_percent: percent,
  senior_lecturer_percent: percent,
  policy_version: z.int().nonnegative().nullish(),
}
const accessSchema = z.object({
  ...defaults,
  can_manage_gross: z.boolean(),
  can_manage_own_course_pricing: z.boolean().optional(),
})
const policySchema = z
  .object({
    ...defaults,
    platform_percent_override: percent,
    platform_share_per_teaching_day: amount,
    platform_share_fixed_total: amount,
    platform_total_amount: amount,
    gross_amount: amount,
    gross_total_amount: amount,
  })
  .nullable()
const lifecycle = z.object({
  version: z.int().positive(),
  can_edit: z.boolean(),
  gross_budget: amount,
  confirmed_count: z.int().nonnegative().optional(),
  claims: z.array(z.object({ status: z.string() })),
})
async function readCommissionAccess(rpc: ScopedRpc, actor: string) {
  return fetchPortalQuery({ userId: actor, key: 'orders:commission_access', ttlMs: 60_000 }, async () =>
    accessSchema.parse(await rpc('commission_access', {})),
  )
}
const ok = <T>(value: T) => ({ ok: true as const, value })
const fail = (error: unknown) => ({ ok: false as const, error })
export async function jobPricing(rpc: ScopedRpc, job: JobDetail, actor: string, internal: boolean) {
  if (job.company_internal || job.dispatch_only) throw new Error('denied')
  const editable = job.status === 'draft' || job.status === 'published'
  const mightCheckPolicy = !job.confirmed_count
  const [access, rowsResult, policyResult, infoResult] = await Promise.all([
    readCommissionAccess(rpc, actor),
    readCommission(rpc, { job: job.id }).then(ok, fail),
    mightCheckPolicy
      ? rpc('commission_offer_policy', { p_job_id: job.id })
          .then((p) => policySchema.parse(p))
          .then(ok, fail)
      : Promise.resolve(ok(null)),
    editable && mightCheckPolicy
      ? readJobLifecycleRaw(rpc, job.id, actor)
          .then((p) => lifecycle.parse(p))
          .then(ok, fail)
      : Promise.resolve(ok(null)),
  ])
  if (!access.can_manage_gross && !access.can_manage_own_course_pricing) throw new Error('denied')
  const rows = access.can_manage_gross
    ? (() => {
        if (!rowsResult.ok) throw rowsResult.error
        return rowsResult.value
      })()
    : []
  if (rows.some((r) => r.currency !== job.currency)) throw new Error('denied')
  const confirmed = rows.filter((r) => r.claim_id !== null),
    offer = rows.find((r) => !r.claim_id)
  const policy = !confirmed.length
    ? (() => {
        if (!policyResult.ok) throw policyResult.error
        return policyResult.value
      })()
    : null
  const info =
    editable && !confirmed.length
      ? (() => {
          if (!infoResult.ok) throw infoResult.error
          return infoResult.value
        })()
      : null
  const first = confirmed[0]
  const correction =
    access.can_manage_gross &&
    first &&
    confirmed.length === 1 &&
    job.capacity === 1 &&
    job.status !== 'archived' &&
    first.pricing_model === 'commission' &&
    first.gross_total_amount !== null &&
    first.lecturer_id &&
    first.lecturer_id !== actor
      ? first.claim_id
      : null
  const unlocked =
    !!info?.can_edit &&
    !info.claims.some((c) => c.status === 'confirmed') &&
    !info.confirmed_count &&
    !job.confirmed_count &&
    (access.can_manage_gross || !!policy)
  return { access, policy, offer, info, confirmed, correction, unlocked, internal, job, actor }
}
export type Pricing = Awaited<ReturnType<typeof jobPricing>>
export type PriceDraft = { mode: 'percent' | 'daily' | 'fixed'; share: string; gross: string }
export function initialPrice({ policy, offer, job }: Pricing): PriceDraft {
  const daily = policy?.platform_share_per_teaching_day,
    fixed = policy?.platform_share_fixed_total
  const gross =
    job.rate_unit === 'fixed_total'
      ? (offer?.gross_total_amount ?? policy?.gross_total_amount)
      : (offer?.gross_amount ?? policy?.gross_amount)
  return {
    mode: fixed != null ? 'fixed' : daily != null ? 'daily' : 'percent',
    share: String(fixed ?? daily ?? policy?.platform_percent_override ?? ''),
    gross: String(gross ?? ''),
  }
}
export function priceQuote(p: Pricing, d: PriceDraft) {
  const { policy, access, offer, internal, job } = p
  const cents = parseInvoiceAmountCents(d.gross)
  if (!cents || !p.unlocked) return
  const rate = cents / 100,
    savedRate = offer?.gross_amount ?? policy?.gross_amount,
    savedTotal = offer?.gross_total_amount ?? policy?.gross_total_amount
  const unit = job.rate_unit
  if (unit !== 'fixed_total' && unit !== 'per_day' && unit !== 'per_hour' && unit !== 'per_teaching_unit')
    return
  const total =
    unit === 'fixed_total'
      ? rate
      : savedRate && savedTotal
        ? rateTotalAtSavedQuantity(rate, savedRate, savedTotal)
        : scheduledRateQuote(rate, unit, job.job_sessions, job.time_zone, templateTeachingUnitMinutes)?.total
  if (!total || total > 9999999999.99) return
  const base = { p_job_id: job.id, p_gross_amount: rate, p_gross_total_amount: total }
  if (d.mode === 'percent') {
    const percent = parseCourseCommission(d.share.trim().replace(',', '.'))
    if (
      Number.isNaN(percent) ||
      (!internal && percent !== null) ||
      (percent === null &&
        (!access.can_manage_gross ||
          policy?.platform_share_per_teaching_day != null ||
          policy?.platform_share_fixed_total != null))
    )
      return
    const regular =
      percent !== null ? 100 - percent : (policy?.regular_lecturer_percent ?? access.regular_lecturer_percent)
    const senior =
      percent !== null ? 100 - percent : (policy?.senior_lecturer_percent ?? access.senior_lecturer_percent)
    return {
      route: 'set_job_commission',
      args: { ...base, p_platform_percent: percent },
      regular: regular != null ? splitFee(total, regular) : null,
      senior: percent === null && senior != null ? splitFee(total, senior) : null,
    }
  }
  if (!internal) return
  const value = parseInvoiceAmountCents(d.share)
  if (value === null) return
  const gross = Math.round(total * 100)
  if (d.mode === 'fixed') {
    if (value > gross) return
    return {
      route: 'set_job_commission_fixed_total',
      args: { ...base, p_platform_share_fixed_total: value / 100 },
      regular: { gross: total, platform: value / 100, lecturer: (gross - value) / 100 },
      senior: null,
    }
  }
  const days = countTeachingDays(job.job_sessions, job.time_zone)
  const split = fixedDailyPlatformSplit(total, value / 100, days)
  if (!split) return
  return {
    route: 'set_job_commission_daily',
    args: { ...base, p_platform_share_per_teaching_day: value / 100 },
    regular: split,
    senior: null,
  }
}
export async function savePrice(rpc: ScopedRpc, p: Pricing, draft: PriceDraft) {
  const quote = priceQuote(p, draft)
  if (!quote) throw new Error('invalid')
  if (p.info?.version) {
    const freshInfo = lifecycle.parse(await readJobLifecycleRaw(rpc, p.job.id, p.actor, true))
    if (
      !freshInfo.can_edit ||
      freshInfo.version !== p.info.version ||
      freshInfo.confirmed_count ||
      freshInfo.claims.some((c) => c.status === 'confirmed')
    ) {
      throw new Error('stale')
    }
  } else {
    const now = await jobPricing(rpc, p.job, p.actor, p.internal)
    if (
      !now.unlocked ||
      now.info?.version !== p.info?.version ||
      JSON.stringify([p.access, p.offer, p.policy]) !== JSON.stringify([now.access, now.offer, now.policy])
    )
      throw new Error('stale')
  }
  await rpc(quote.route, quote.args)
  invalidatePortalQueries(`orders:job_lifecycle:${p.job.id}`)
}
