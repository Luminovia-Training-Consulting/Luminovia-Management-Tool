import { describe, it, expect, vi } from 'vitest'
import {
  initialPlan,
  normalizedPlan,
  blankLine,
  reviewOffer,
  confirmOffer,
  applyPreset,
  readOfferCompensation,
  listPresets,
  savePreset,
  archivePreset,
  buildBreakdownRows,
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
  it('reads offer compensation and handles null responses', async () => {
    const rpc = vi.fn().mockResolvedValueOnce(null).mockResolvedValueOnce(offer)
    expect(await readOfferCompensation(rpc, job)).toBeNull()
    expect(rpc).toHaveBeenCalledWith('training_offer_compensation', {
      p_job_id: job,
      p_action: 'read',
      p_expected_version: null,
      p_payload: null,
    })
    expect((await readOfferCompensation(rpc, job))?.job_id).toBe(job)
  })
  it('lists active presets, saves without mutating session_rates, and archives with revision checks', async () => {
    const active = {
      id: slot,
      name: 'Präsenz EUR',
      currency: 'EUR' as const,
      revision: 1,
      base_rate: '100',
      rate_unit: 'per_day' as const,
      configuration: plan().configuration,
      archived_at: null,
    }
    const archived = {
      ...active,
      id: job,
      name: 'Alt',
      archived_at: '2026-12-01T10:00:00Z',
    }
    const rpc = vi.fn().mockResolvedValueOnce([active, archived])
    const listed = await listPresets(rpc, org)
    expect(listed).toHaveLength(1)
    expect(listed[0]?.id).toBe(slot)

    const p = plan()
    p.configuration.components[0] = {
      ...p.configuration.components[0]!,
      basis: 'physical_session',
      reason: 'Sonderpreis',
      session_rates: { [slot]: '40' },
    }
    const preview = {
      components: [],
      currency: 'EUR' as const,
      base_customer: 100,
      base_lecturer: 80,
      customer_total: 140,
      lecturer_total: 120,
      platform_total: 20,
      paid_teaching_minutes: 480,
      teaching_days: 1,
      physical_days: 1,
    }
    rpc.mockResolvedValueOnce({ ...offer, plan: p, preview })
    const reviewed = await reviewOffer(rpc, offer, p)
    const zeroBaseOffer: Offer = { ...offer, base_rate: '0' }
    await expect(savePreset(rpc, zeroBaseOffer, p, reviewed, 'x'.repeat(121))).rejects.toThrow(
      'preset_invalid',
    )
    rpc.mockResolvedValueOnce({ ...active, id: job, revision: 1 })
    const saved = await savePreset(rpc, zeroBaseOffer, p, reviewed, ' Neu ')
    expect(saved.id).toBe(job)
    expect(p.configuration.components[0]?.session_rates).toEqual({ [slot]: '40' })
    expect(rpc).toHaveBeenLastCalledWith(
      'training_commercial_presets',
      expect.objectContaining({
        p_action: 'save',
        p_organisation_id: org,
        p_preset_id: null,
        p_expected_revision: 0,
        p_payload: expect.objectContaining({
          name: 'Neu',
          base_rate: null,
          rate_unit: null,
          configuration: expect.objectContaining({
            components: [expect.not.objectContaining({ session_rates: expect.anything() })],
          }),
        }),
      }),
    )

    rpc.mockResolvedValueOnce({ ...active, revision: 2 })
    expect((await archivePreset(rpc, org, active)).revision).toBe(2)
    rpc.mockResolvedValueOnce({ ...active, revision: 1 })
    await expect(archivePreset(rpc, org, active)).rejects.toThrow('preset_receipt')
  })
  it('formats breakdown rows with base, components, and total', () => {
    const rows = buildBreakdownRows(
      {
        components: [
          {
            ...blankLine(),
            customer_rate: '50',
            units: 2,
            customer_amount: 100,
            lecturer_amount: 100,
            platform_amount: 0,
          },
        ],
        currency: 'EUR',
        base_customer: 400,
        base_lecturer: 300,
        customer_total: 500,
        lecturer_total: 400,
        platform_total: 100,
        paid_teaching_minutes: 480,
        teaching_days: 2,
        physical_days: 2,
      },
      new Intl.NumberFormat('de-DE', { maximumFractionDigits: 4 }),
    )
    expect(rows.map((row) => row.key)).toEqual(['base', 'line-0', 'total'])
    expect(rows[0]?.platform).toBe(100)
    expect(rows[1]?.label).toBe('Vor-Ort-Pauschale')
    expect(rows[2]?.emphasis).toBe(true)
  })
})
