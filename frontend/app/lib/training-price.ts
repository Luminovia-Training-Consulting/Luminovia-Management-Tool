import { z } from 'zod'
import {
  trainingOfferCompensationSchema,
  trainingPlanSchema,
  trainingCommercialPresetSchema,
  type TrainingComponent,
  type TrainingPlan,
  type CommercialPreset,
} from '../../shared/courses/training-commercial-types'
import {
  allowsSessionRates,
  usesManualQuantity,
  usesAgreedRate,
  previewTrainingPlan,
  physicalBases,
} from '../../shared/courses/training-preview'
import type { ScopedRpc } from './scoped-rpc'
export type { TrainingPlan, TrainingComponent, CommercialPreset }
export type Offer = z.infer<typeof trainingOfferCompensationSchema>
export {
  componentKinds,
  componentBases,
  commissionTreatments,
} from '../../shared/courses/training-commercial-types'
export { allowsSessionRates, usesManualQuantity, usesAgreedRate, physicalBases }
export const basisNames: Record<TrainingComponent['basis'], string> = {
  course: 'Kurs',
  assignment: 'Auftrag',
  session: 'Termin',
  teaching_day: 'Unterrichtstag',
  teaching_hour: 'Zeitstunde',
  teaching_unit: 'Unterrichtseinheit',
  physical_day: 'Präsenztag',
  physical_session: 'Präsenztermin',
  kilometre: 'Kilometer',
  night: 'Übernachtung',
  fixed_total: 'Pauschale',
  agreed_quantity: 'Vereinbarte Menge',
}
export const treatmentNames: Record<TrainingComponent['treatment'], string> = {
  commission: 'Vertragliche Aufteilung',
  pass_through: 'Vollständig an die Lehrkraft',
  custom: 'Festes Honorar',
  fixed_platform: 'Fester Plattformanteil',
}
export const rateNames: Record<Offer['rate_unit'], string> = {
  per_day: 'je Tag',
  per_hour: 'je Stunde',
  per_teaching_unit: 'je Unterrichtseinheit',
  fixed_total: 'pauschal',
}
export function blankLine(): TrainingComponent {
  return {
    kind: 'on_site',
    basis: 'physical_day',
    treatment: 'pass_through',
    label: '',
    customer_rate: '',
    reason: '',
  }
}
export function initialPlan(offer: Offer): TrainingPlan {
  // Project the server snapshot onto the current schedule. Stale sessions cannot be sent back.
  const entries = offer.sessions.flatMap(({ id }) => {
    const value = offer.plan?.unpaid_breaks[id]
    return value ? [[id, value]] : []
  })
  return trainingPlanSchema.parse({
    configuration: offer.plan?.configuration ?? { unit_minutes: 45, components: [] },
    unpaid_breaks: Object.fromEntries(entries),
  })
}
function fail(message: string): never {
  throw new Error(message)
}
function rateText(raw: string | undefined, what: string, quantity = false) {
  const text = raw?.trim().replace(',', '.') ?? ''
  if (
    !(quantity ? /^\d{1,10}(?:\.\d{1,3})?$/ : /^\d{1,10}(?:\.\d{1,2})?$/).test(text) ||
    (quantity && Number(text) === 0)
  )
    fail(what + ' prüfen.')
  return text
}
export function normalizedPlan(offer: Offer, plan: TrainingPlan): TrainingPlan {
  if (!offer.editable) fail('Der Auftrag ist bereits fest vereinbart.')
  const { unit_minutes: unit, components } = plan.configuration
  if (!Number.isInteger(unit) || unit < 1 || unit > 1440)
    fail('Eine Unterrichtseinheit muss 1 bis 1.440 Minuten lang sein.')
  const pauses: Record<string, number> = {}
  const physical = new Set<string>()
  for (const s of offer.sessions) {
    const n = plan.unpaid_breaks[s.id] ?? 0
    if (!Number.isSafeInteger(n) || n < 0 || n * 60000 > Date.parse(s.ends_at) - Date.parse(s.starts_at))
      fail('Die unbezahlte Pause passt nicht zum Termin.')
    if (n > 0) pauses[s.id] = n
    if (s.physical) physical.add(s.id)
  }
  const lines = components.map((row, index) => {
    const label = 'Position ' + (index + 1) + ' · '
    if (row.kind === 'other' && !row.label.trim()) fail(label + 'Bezeichnung fehlt.')
    if (row.kind === 'on_site' && !physicalBases.some((k) => k === row.basis))
      fail(label + 'Präsenzbezug prüfen.')
    const rate = rateText(row.customer_rate, label + 'Preis')
    const line: TrainingComponent = {
      kind: row.kind,
      basis: row.basis,
      treatment: row.treatment,
      customer_rate: rate,
      label: row.label.trim(),
      reason: row.reason.trim(),
    }
    if (usesManualQuantity(row.basis)) line.quantity = rateText(row.quantity, label + 'Menge', true)
    if (usesAgreedRate(row.treatment)) {
      line.agreed_rate = rateText(row.agreed_rate, label + 'Anteil')
      if (Number(line.agreed_rate) > Number(rate)) fail(label + 'Der Anteil übersteigt den Preis.')
    }
    if (allowsSessionRates(row)) {
      for (const [id, n] of Object.entries(row.session_rates ?? {})) {
        if (!n.trim()) continue
        if (!physical.has(id)) fail(label + 'Abweichender Preis ohne gültigen Präsenztermin.')
        line.session_rates ??= {}
        line.session_rates[id] = rateText(n, label + 'Terminpreis')
      }
    }
    if ((line.quantity || line.agreed_rate || line.session_rates) && !line.reason)
      fail(label + 'Begründung fehlt.')
    return line
  })
  return trainingPlanSchema.parse({
    configuration: { unit_minutes: unit, components: lines },
    unpaid_breaks: pauses,
  })
}
function verified(value: unknown, job: string) {
  const result = trainingOfferCompensationSchema.parse(value)
  if (
    result.job_id !== job ||
    (result.preview && result.preview.currency !== result.currency) ||
    result.accepted.some((s) => s.snapshot.currency !== result.currency) ||
    new Set(result.sessions.map((s) => s.id)).size !== result.sessions.length
  )
    throw new Error('offer_mismatch')
  return result
}
function argumentsFor(
  job: string,
  action: 'read' | 'preview' | 'save',
  version: number | null,
  plan: TrainingPlan | null,
) {
  return { p_job_id: z.uuid().parse(job), p_action: action, p_expected_version: version, p_payload: plan }
}
export async function readOffer(rpc: ScopedRpc, job: string) {
  const data = await rpc('training_offer_compensation', argumentsFor(job, 'read', null, null))
  return data === null ? null : verified(data, job)
}
function checkResult(offer: Offer, result: Offer, plan: TrainingPlan, save: boolean) {
  const version = result.terms_version - offer.terms_version
  if (
    result.organisation_id !== offer.organisation_id ||
    result.currency !== offer.currency ||
    !result.editable ||
    (version !== 0 && (!save || version !== 1)) ||
    Boolean(plan.configuration.components.length) !== Boolean(result.preview)
  )
    throw new Error('quote_mismatch')
  return result
}
function signature(offer: Offer, plan: TrainingPlan) {
  return JSON.stringify([offer.job_id, offer.terms_version, offer.organisation_id, offer.currency, plan])
}
export async function reviewOffer(rpc: ScopedRpc, offer: Offer, draft: TrainingPlan) {
  const plan = normalizedPlan(offer, draft)
  const local = previewTrainingPlan(offer, plan)
  const preview =
    local ??
    checkResult(
      offer,
      verified(
        await rpc(
          'training_offer_compensation',
          argumentsFor(offer.job_id, 'preview', offer.terms_version, plan),
        ),
        offer.job_id,
      ),
      plan,
      false,
    ).preview
  return { signature: signature(offer, plan), local: !!local, plan, preview }
}
export type ReviewedOffer = Awaited<ReturnType<typeof reviewOffer>>
function reviewed(offer: Offer, draft: TrainingPlan, review: ReviewedOffer) {
  const payload = normalizedPlan(offer, draft)
  if (signature(offer, payload) !== review.signature) throw new Error('review_required')
  return payload
}
export async function confirmOffer(rpc: ScopedRpc, offer: Offer, draft: TrainingPlan, review: ReviewedOffer) {
  const payload = reviewed(offer, draft, review)
  const data = await rpc(
    'training_offer_compensation',
    argumentsFor(offer.job_id, 'save', offer.terms_version, payload),
  )
  return checkResult(offer, verified(data, offer.job_id), payload, true)
}
export async function presetsFor(rpc: ScopedRpc, company: string) {
  const data = await rpc('training_commercial_presets', {
    p_organisation_id: z.uuid().parse(company),
    p_action: 'list',
    p_preset_id: null,
    p_expected_revision: null,
    p_payload: null,
  })
  const rows = z.array(trainingCommercialPresetSchema).parse(data)
  if (new Set(rows.map((s) => s.id)).size !== rows.length) throw new Error('preset_duplicate')
  return rows
}
export function applyPreset(offer: Offer, current: TrainingPlan, preset: CommercialPreset): TrainingPlan {
  if (!offer.editable || preset.currency !== offer.currency) throw new Error('preset_currency')
  return trainingPlanSchema.parse({
    configuration: preset.configuration,
    unpaid_breaks: current.unpaid_breaks,
  })
}
export async function savePreset(
  rpc: ScopedRpc,
  offer: Offer,
  draft: TrainingPlan,
  review: ReviewedOffer,
  name: string,
  existing?: CommercialPreset,
) {
  const { configuration } = reviewed(offer, draft, review)
  if (!name.trim() || !configuration.components.length || (existing && existing.currency !== offer.currency))
    throw new Error('preset_invalid')
  for (const line of configuration.components) delete line.session_rates
  const payload = {
    configuration,
    currency: offer.currency,
    name: name.trim(),
    base_rate: offer.base_rate,
    rate_unit: offer.rate_unit,
  }
  const result = trainingCommercialPresetSchema.parse(
    await rpc('training_commercial_presets', {
      p_action: 'save',
      p_organisation_id: offer.organisation_id,
      p_preset_id: existing?.id ?? null,
      p_expected_revision: existing?.revision ?? 0,
      p_payload: payload,
    }),
  )
  if (
    (existing && existing.id !== result.id) ||
    result.currency !== offer.currency ||
    result.revision <= (existing?.revision ?? 0)
  )
    throw new Error('preset_receipt')
  return result
}
export async function archivePreset(rpc: ScopedRpc, company: string, preset: CommercialPreset) {
  const result = trainingCommercialPresetSchema.parse(
    await rpc('training_commercial_presets', {
      p_action: 'archive',
      p_organisation_id: z.uuid().parse(company),
      p_preset_id: preset.id,
      p_expected_revision: preset.revision,
      p_payload: null,
    }),
  )
  if (result.id !== preset.id) throw new Error('preset_receipt')
  return result
}
