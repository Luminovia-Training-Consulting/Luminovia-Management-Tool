import { z } from 'zod'
import { hasTeachingRole } from '../../shared/auth/internal-capabilities'
import {
  trainingAssignmentCompensationSchema,
  type TrainingComponent,
} from '../../shared/courses/training-commercial-types'
import { currencyCodes } from '../../shared/courses/currencies'
import { exactCents } from '../../shared/finance/exact-money'
import type { ScopedRpc } from './scoped-rpc'
import type { Person } from './people-directory'
import type { PeopleContext } from './people-details'

const dailyMax = 999_999_999_999.99
const value = (max: number) =>
  z
    .number()
    .min(0)
    .max(max)
    .refine((n) => exactCents(n) !== null)
const record = z.object({
  mode: z.enum(['daily', 'percent']),
  percent: value(100),
  daily_rate: value(dailyMax),
  currency: z.enum(currencyCodes),
  version: z.int().positive(),
  is_customized: z.boolean(),
})
export type Compensation = z.infer<typeof record>
export type PayDraft = {
  mode: Compensation['mode']
  percent: string
  daily: string
  currency: Compensation['currency']
}
export const kinds: Record<TrainingComponent['kind'], string> = {
  on_site: 'Präsenz',
  travel: 'Reisekosten',
  mileage: 'Fahrtstrecke',
  accommodation: 'Übernachtung',
  preparation: 'Vorbereitung',
  examination: 'Prüfung',
  assessment: 'Bewertung',
  materials: 'Material',
  administration: 'Verwaltung',
  paid_travel_time: 'Reisezeit',
  cancellation: 'Ausfall',
  other: 'Sonstiges',
}
export function mayEditCompensation(
  ctx: Pick<PeopleContext, 'session' | 'permissions' | 'signal'>,
  person: Pick<Person, 'id' | 'account'>,
) {
  return (
    !ctx.signal?.aborted &&
    ctx.session.user.id !== person.id &&
    ctx.permissions.includes('finance.gross.read') &&
    (!person.account || hasTeachingRole(person.account.roles))
  )
}
export function decimalRate(input: string, limit: number) {
  const normalized = input.trim().replace(',', '.')
  if (!/^(?:\d+(?:\.\d{0,2})?|\.\d{1,2})$/.test(normalized)) return
  const parsed = Number(normalized)
  return parsed <= limit && exactCents(parsed) !== null ? parsed : undefined
}
export function payDraft(row: Compensation): PayDraft {
  return {
    mode: row.mode,
    percent: String(row.percent),
    daily: String(row.daily_rate),
    currency: row.currency,
  }
}
export function payTerms(row: Compensation, draft: PayDraft) {
  const daily = draft.mode === 'daily'
  const entered = decimalRate(daily ? draft.daily : draft.percent, daily ? dailyMax : 100)
  if (
    entered === undefined ||
    !currencyCodes.includes(draft.currency) ||
    !['daily', 'percent'].includes(draft.mode)
  )
    return
  // Only the visible field may change. Preserve the prior amount in the other mode.
  return {
    p_expected_version: row.version,
    p_mode: draft.mode,
    p_percent: daily ? row.percent : entered,
    p_daily_rate: daily ? entered : row.daily_rate,
    p_currency: daily ? draft.currency : row.currency,
  }
}
export async function readCompensation(rpc: ScopedRpc, user: string) {
  return record.parse(await rpc('lecturer_compensation', { p_user_id: z.uuid().parse(user) }))
}
export async function saveCompensation(rpc: ScopedRpc, user: string, row: Compensation, draft: PayDraft) {
  const terms = payTerms(row, draft)
  if (!terms) throw new Error('invalid_rate')
  const saved = record.parse(
    await rpc('save_lecturer_compensation', { p_user_id: z.uuid().parse(user), ...terms }),
  )
  if (
    saved.version !== row.version + 1 ||
    !saved.is_customized ||
    saved.mode !== terms.p_mode ||
    saved.daily_rate !== terms.p_daily_rate ||
    saved.percent !== terms.p_percent ||
    saved.currency !== terms.p_currency
  )
    throw new Error('unexpected_compensation')
  return saved
}
export async function readAcceptedBreakdown(rpc: ScopedRpc, claim: string) {
  return trainingAssignmentCompensationSchema
    .nullable()
    .parse(await rpc('training_assignment_compensation', { p_claim_id: z.uuid().parse(claim) }))
}
