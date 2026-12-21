import { describe, it, expect, vi } from 'vitest'
import {
  initialPlan,
  normalizedPlan,
  blankLine,
  reviewOffer,
  confirmOffer,
  applyPreset,
  type Offer,
} from '../app/lib/training-price'
const job = '1dfa270d-07b9-4bdb-92d8-68d940d7272b'
const org = '90990f89-1b9a-4410-9822-3071f801e396'
const slot = '86027c97-4536-4518-878d-37aaf37a3c30'
const offer: Offer = {
  job_id: job,
  organisation_id: org,
  currency: 'EUR',
  terms_version: 3,
  editable: true,
  base_rate: '100',
  rate_unit: 'per_day',
  plan: null,
  preview: null,
  accepted: [],
  sessions: [
    { id: slot, starts_at: '2027-01-18T08:00:00Z', ends_at: '2027-01-18T16:00:00Z', physical: true },
  ],
}
function plan() {
  const p = initialPlan(offer)
  p.configuration.components = [{ ...blankLine(), customer_rate: '25' }]
  return p
}
describe('training price review', () => {
  it('preserves current schedule and rejects invalid quantities and breaks', () => {
    const p = plan()
    p.unpaid_breaks[slot] = 30
    expect(normalizedPlan(offer, p).unpaid_breaks).toEqual({ [slot]: 30 })
    p.unpaid_breaks[slot] = 481
    expect(() => normalizedPlan(offer, p)).toThrow()
    const q = plan()
    q.configuration.components[0]!.basis = 'kilometre'
    q.configuration.components[0]!.quantity = '-5'
    expect(() => normalizedPlan(offer, q)).toThrow()
  })
  it('requires a current review before saving and verifies the returned version', async () => {
    const p = plan()
    const preview = {
      components: [],
      currency: 'EUR',
      base_customer: 100,
      base_lecturer: 80,
      customer_total: 125,
      lecturer_total: 105,
      platform_total: 20,
      paid_teaching_minutes: 480,
      teaching_days: 1,
      physical_days: 1,
    }
    const rpc = vi.fn().mockResolvedValue({ ...offer, plan: p, preview })
    const reviewed = await reviewOffer(rpc, offer, p)
    expect(rpc).toHaveBeenCalledWith(
      'training_offer_compensation',
      expect.objectContaining({ p_action: 'preview', p_expected_version: 3 }),
    )
    const changed = plan()
    changed.configuration.components[0]!.customer_rate = '26'
    await expect(confirmOffer(rpc, offer, changed, reviewed)).rejects.toThrow('review_required')
    rpc.mockResolvedValue({ ...offer, terms_version: 4, plan: p, preview })
    expect((await confirmOffer(rpc, offer, p, reviewed)).terms_version).toBe(4)
    rpc.mockResolvedValue({ ...offer, terms_version: 8, plan: p, preview })
    await expect(confirmOffer(rpc, offer, p, reviewed)).rejects.toThrow('quote_mismatch')
  })
  it('rejects preset currencies that differ from the offer', () => {
    const preset = {
      id: slot,
      name: 'Standard',
      currency: 'USD' as const,
      revision: 1,
      base_rate: null,
      rate_unit: null,
      configuration: plan().configuration,
    }
    expect(() => applyPreset(offer, plan(), preset)).toThrow('preset_currency')
    expect(applyPreset(offer, plan(), { ...preset, currency: 'EUR' }).configuration.components).toHaveLength(
      1,
    )
  })
})
