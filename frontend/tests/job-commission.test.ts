import { it, expect, vi } from 'vitest'
import type { JobDetail } from '../app/lib/jobs'
import { initialPrice, priceQuote, jobPricing, savePrice } from '../app/lib/job-commission'
import { splitSnapshot, saveSplit, splitAdjustment } from '../app/lib/job-split'
import { retries } from '../app/lib/request-key'
import type { ScopedRpc } from '../app/lib/scoped-rpc'
const uuid = () => crypto.randomUUID(),
  id = uuid(),
  claim = uuid(),
  actor = uuid(),
  lecturer = uuid()
const job = {
  id,
  capacity: 1,
  confirmed_count: 0,
  status: 'draft',
  rate_unit: 'per_day',
  currency: 'EUR',
  time_zone: 'Europe/Berlin',
  job_sessions: [{ starts_at: '2026-03-20T08:00:00Z', ends_at: '2026-03-20T12:00:00Z' }],
} as JobDetail
const row = {
  job_id: id,
  claim_id: null,
  organisation_id: null,
  organisation_name: 'Test',
  title: 'Kurs',
  status: 'draft',
  pricing_model: 'commission',
  currency: 'EUR',
  gross_amount: 100,
  gross_total_amount: 300,
  platform_total_amount: null,
  lecturer_net_amount: null,
  lecturer_net_total_amount: null,
  lecturer_id: null,
  lecturer_name: null,
  accepted_at: null,
}
function fixture() {
  let version = 4
  const mock = vi.fn<(name: string, args?: Record<string, unknown>) => Promise<unknown>>(async (name) => {
    switch (name) {
      case 'commission_access':
        return { can_manage_gross: true }
      case 'job_commission_report':
        return [row]
      case 'commission_offer_policy':
        return { regular_lecturer_percent: 60, senior_lecturer_percent: 75 }
      case 'job_lifecycle':
        return { version, can_edit: true, claims: [] }
      default:
        return null
    }
  })
  return { rpc: mock as unknown as ScopedRpc, mock, advance: () => version++ }
}
it('uses saved quantity before the schedule, correctly rounds in cents and binds the write to a fresh quote', async () => {
  const { rpc, mock, advance } = fixture(),
    p = await jobPricing(rpc, job, actor, true)
  const draft = { ...initialPrice(p), gross: '125,05' }
  const quote = priceQuote(p, draft)
  expect(quote?.args).toEqual({
    p_job_id: id,
    p_gross_amount: 125.05,
    p_gross_total_amount: 375.15,
    p_platform_percent: null,
  })
  expect(quote?.regular?.lecturer).toBe(225.09)
  await savePrice(rpc, p, draft)
  expect(mock).toHaveBeenLastCalledWith('set_job_commission', quote!.args)
  advance()
  await expect(savePrice(rpc, p, draft)).rejects.toThrow('stale')
  expect(mock.mock.calls.filter(([name]) => name === 'set_job_commission')).toHaveLength(1)
})
it('prevents out-of-scope daily prices and invalid fixed totals', async () => {
  const { rpc } = fixture(),
    p = await jobPricing(rpc, job, actor, true)
  const d = { ...initialPrice(p), mode: 'daily' as const, share: '12,30' }
  expect(priceQuote(p, d)?.args).toMatchObject({
    p_platform_share_per_teaching_day: 12.3,
  })
  expect(priceQuote({ ...p, internal: false }, d)).toBeUndefined()
  expect(priceQuote(p, { ...d, mode: 'fixed', share: '300.01' })).toBeUndefined()
  expect(priceQuote(p, { ...d, mode: 'fixed', share: '50' })?.regular?.lecturer).toBe(250)
})
it('loads accepted splits only for a single other lecturer, without requesting a private fallback policy', async () => {
  const { clearPortalQueries } = await import('../app/lib/query-client')
  clearPortalQueries()
  const accepted = { ...row, claim_id: claim, lecturer_id: lecturer }
  const assigned = { ...job, confirmed_count: 1, status: 'filled' as const }
  const rpc = vi.fn().mockResolvedValueOnce({ can_manage_gross: true }).mockResolvedValueOnce([accepted])
  expect((await jobPricing(rpc, assigned, actor, true)).correction).toBe(claim)
  expect(rpc).toHaveBeenCalledTimes(2)
  clearPortalQueries()
  rpc.mockResolvedValueOnce({ can_manage_gross: true }).mockResolvedValueOnce([accepted])
  expect((await jobPricing(rpc, assigned, lecturer, true)).correction).toBeNull()
})
it('sends only net values, current version, request ID and reason for a correction', async () => {
  const snap = {
    job_id: id,
    version: 4,
    assignment_id: claim,
    can_edit_compensation: true,
    can_edit_gross: false,
    fields: {
      rate_unit: 'per_day',
      amount: 40,
      total_amount: 120,
      gross_amount: 100,
      gross_total_amount: 300,
      currency: 'EUR',
    },
  }
  const rpc = vi
    .fn()
    .mockResolvedValueOnce(snap)
    .mockResolvedValueOnce({ ...snap, version: 5, amendment_id: uuid() })
  const previous = await splitSnapshot(rpc, id, claim)
  const d = {
    mode: 'percent' as const,
    share: '15.25',
    rate: '',
    total: '',
    reason: 'Preisanpassung',
  }
  await saveSplit(rpc, previous, d, retries())
  expect(rpc).toHaveBeenLastCalledWith('apply_job_direct_edit', {
    p_job_id: id,
    p_expected_version: 4,
    p_payload: { amount: 84.75, total_amount: 254.25 },
    p_request_id: expect.any(String),
    p_reason: d.reason,
  })
  expect(splitAdjustment(previous, { ...d, mode: 'fixed', share: '150' })).toEqual({
    amount: 50,
    total_amount: 150,
  })
  expect(splitAdjustment(previous, { ...d, share: '100' })).toBeUndefined()
  rpc.mockResolvedValueOnce(snap)
  await expect(splitSnapshot(rpc, id, uuid())).rejects.toThrow('denied')
})
