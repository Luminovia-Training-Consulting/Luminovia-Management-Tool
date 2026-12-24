import { z } from 'zod'
import { financeCurrencies } from './finance'
import { claimMessages } from './job-claim'
import type { Retry } from './request-key'
import type { ScopedRpc } from './scoped-rpc'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })

export const replacementQuoteSchema = z.object({
  amount: z.number().nonnegative(),
  total_amount: z.number().nonnegative(),
  currency: z.enum(financeCurrencies),
  rate_unit: z.string(),
  terms: z.string().nullable(),
  terms_version: z.number().int().positive(),
})

export const replacementOfferSchema = z.object({
  id: uuid,
  title: z.string(),
  job_id: uuid,
  time_zone: z.string(),
  status: z.enum(['open', 'completed', 'cancelled']),
  mode: z.enum(['open', 'selected']),
  emergency: z.boolean(),
  version: z.number().int().positive(),
  created_at: instant,
  can_cancel: z.boolean(),
  can_claim: z.boolean(),
  quote: replacementQuoteSchema.nullable(),
  reason: z.string().nullable(),
  sessions: z.array(z.object({ starts_at: instant, ends_at: instant })),
})

export const replacementAssignmentSchema = z.object({
  claim_id: uuid,
  job_id: uuid,
  title: z.string(),
  lecturer: z.string().nullable(),
})

export const replacementCandidateSchema = z.object({
  id: uuid,
  display_name: z.string(),
})

const claimResultSchema = z.object({
  status: z.string(),
  claim_id: uuid.optional(),
})

export type ReplacementOffer = z.infer<typeof replacementOfferSchema>
export type ReplacementAssignment = z.infer<typeof replacementAssignmentSchema>
export type ReplacementCandidate = z.infer<typeof replacementCandidateSchema>
export type ReplacementMode = ReplacementOffer['mode']
export type ReplacementRequestInput = {
  claimId: string
  reason: string
  mode: ReplacementMode
  invitedUserIds: string[]
  emergency: boolean
}

export const replacementStatusLabels: Record<ReplacementOffer['status'], string> = {
  open: 'Offen',
  completed: 'Übernommen',
  cancelled: 'Zurückgezogen',
}

export const replacementModeLabels: Record<ReplacementMode, string> = {
  open: 'Offene Ausschreibung',
  selected: 'Gezielte Einladung',
}

export const replacementRateLabels: Record<string, string> = {
  fixed_total: 'Pauschal',
  per_day: 'Pro Tag',
  per_hour: 'Pro Stunde',
  per_teaching_unit: 'Pro Unterrichtseinheit',
}

export function replacementClaimMessage(status: string): string {
  if (Object.hasOwn(claimMessages, status)) {
    return claimMessages[status as keyof typeof claimMessages]
  }
  return 'Übernahme konnte nicht bestätigt werden. Bitte den aktuellen Stand prüfen.'
}

export async function loadReplacementBoard(rpc: ScopedRpc) {
  const [rawOffers, rawAssignments] = await Promise.all([
    rpc('replacement_marketplace', {}),
    rpc('replacement_assignments', {}),
  ])
  return {
    offers: z.array(replacementOfferSchema).parse(rawOffers),
    assignments: z.array(replacementAssignmentSchema).parse(rawAssignments),
  }
}

export async function searchReplacementCandidates(rpc: ScopedRpc, claimId: string, search: string) {
  const sanitized = search.replaceAll('\0', '').trim()
  const rows = await rpc('substitution_candidates', {
    p_claim_id: uuid.parse(claimId),
    p_search: z.string().max(120).parse(sanitized),
    p_limit: 50,
  })
  return z.array(replacementCandidateSchema).parse(rows ?? [])
}

export function isValidReplacementRequest(input: ReplacementRequestInput) {
  const reasonLength = Array.from(input.reason.trim()).length
  if (reasonLength < 5 || reasonLength > 1000 || input.reason.includes('\0')) return false
  if (!uuid.safeParse(input.claimId).success) return false
  if (input.mode === 'selected') {
    return input.invitedUserIds.length > 0 && input.invitedUserIds.length <= 50
  }
  return input.invitedUserIds.length === 0
}

export async function openReplacement(rpc: ScopedRpc, input: ReplacementRequestInput, key: Retry) {
  const reason = input.reason.trim()
  const invited =
    input.mode === 'selected' ? [...new Set(input.invitedUserIds.map((item) => uuid.parse(item)))] : []
  if (!isValidReplacementRequest({ ...input, reason, invitedUserIds: invited })) {
    throw new Error('invalid_replacement_request')
  }
  const args = {
    p_claim_id: uuid.parse(input.claimId),
    p_reason: reason,
    p_mode: input.mode,
    p_invited_user_ids: invited,
    p_emergency: input.emergency,
  }
  return uuid.parse(await rpc('request_replacement', { ...args, p_request_id: key(args) }))
}

export async function claimReplacement(rpc: ScopedRpc, offer: ReplacementOffer, key: Retry) {
  if (!offer.can_claim || !offer.quote) throw new Error('replacement_not_claimable')
  const args = {
    p_offer_id: uuid.parse(offer.id),
    p_expected_version: z.number().int().positive().parse(offer.version),
    p_terms_version: z.number().int().positive().parse(offer.quote.terms_version),
  }
  return claimResultSchema.parse(await rpc('claim_replacement', { ...args, p_request_id: key(args) }))
}

export async function cancelReplacement(rpc: ScopedRpc, offer: ReplacementOffer, key: Retry) {
  if (!offer.can_cancel) throw new Error('replacement_not_cancellable')
  const args = {
    p_offer_id: uuid.parse(offer.id),
    p_expected_version: z.number().int().positive().parse(offer.version),
  }
  return uuid.parse(await rpc('cancel_replacement', { ...args, p_request_id: key(args) }))
}
