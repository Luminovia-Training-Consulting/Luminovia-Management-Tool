import { it, expect, vi } from 'vitest'
import {
  changeScope,
  fetchCases,
  fetchChange,
  fetchCandidates,
  fetchWithdrawals,
  changePayload,
  createForm,
  decideChange,
  allowedDecisions,
  saveChange,
} from '../app/lib/assignment-changes'
import { change, claim, job, staff, id, at, candidate, summary, original } from './fixtures/amendments'
it('forwards opaque cursors and never broadens an invalid link', async () => {
  expect(changeScope([claim], undefined)).toBeNull()
  expect(changeScope('bad', claim)).toBeNull()
  const rpc = vi.fn().mockResolvedValue({ items: [summary], next_cursor: null })
  await fetchCases(rpc, { claim, job }, true, { at, id })
  expect(rpc).toHaveBeenCalledWith('assignment_change_cases_page', {
    p_claim_id: claim,
    p_job_id: job,
    p_history: true,
    p_after_at: at,
    p_after_id: id,
  })
  await expect(fetchCases(rpc, { claim: staff, job }, true)).rejects.toThrow('denied')
  rpc.mockResolvedValueOnce([change])
  await expect(fetchChange(rpc, job)).rejects.toThrow('denied')
  rpc.mockResolvedValueOnce([candidate])
  await expect(fetchCandidates(rpc, { claim, job: null })).resolves.toHaveLength(1)
  expect(rpc).toHaveBeenLastCalledWith('changeable_assignments_for_link', {
    p_job_id: null,
    p_claim_id: claim,
  })
  rpc.mockResolvedValueOnce({ items: [], next_cursor: null })
  await fetchWithdrawals(rpc, false)
  expect(rpc).toHaveBeenLastCalledWith('assignment_withdrawal_cases', {
    p_history: false,
    p_after_at: null,
    p_after_id: null,
  })
})
it('blocks missing disclosure, review and rejected versions without invoking a write', async () => {
  const rpc = vi.fn().mockResolvedValue(id)
  await expect(decideChange(rpc, change, 'accept', '', false, staff)).rejects.toThrow('denied')
  await expect(
    decideChange(rpc, { ...change, awaits_location_disclosure: true }, 'accept', '', true, staff),
  ).rejects.toThrow('denied')
  await expect(decideChange(rpc, change, 'reject', '  no ', true, staff)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  expect(await decideChange(rpc, change, 'accept', 'reviewed', true, staff)).toBe(id)
  expect(rpc).toHaveBeenCalledWith('assignment_change_action', {
    p_action: 'accept',
    p_id: id,
    p_expected_version: 3,
    p_request_id: staff,
    p_note: 'reviewed',
  })
  rpc.mockResolvedValueOnce(job)
  await expect(decideChange(rpc, change, 'accept', '', true, staff)).rejects.toThrow('unexpected_receipt')
})
it('uses the dedicated commercial review and prevents a direct correction on behalf of a client', async () => {
  const review = {
    ...change,
    review_mode: 'management' as const,
    status: 'submitted' as const,
    can_review: true,
  }
  expect(allowedDecisions(review)).toEqual(['reject'])
  const rpc = vi.fn().mockResolvedValue(id)
  await decideChange(rpc, { ...review, can_approve: true }, 'approve', '', true, staff)
  expect(rpc.mock.calls[0]![0]).toBe('decide_company_assignment_change')
  expect(
    allowedDecisions({ ...change, can_apply_direct_correction: true, requested_by_customer: true }),
  ).not.toContain('apply_direct_correction')
})
it('preserves exact timestamps, rejects ambiguous, overlapping and started changes', () => {
  const draft = { ...candidate, can_direct_schedule_correct: true }
  const form = { ...createForm(draft), reason: 'Prüfung der Zeiten' }
  expect(changePayload(draft, form, true).changes).toMatchObject({ sessions: original.sessions })
  const slot = form.slots[0]!
  expect(() => changePayload(draft, { ...form, slots: [slot, slot] }, true)).toThrow('schedule')
  expect(() =>
    changePayload(draft, { ...form, slots: [{ ...slot, start: '2027-10-31T02:10' }] }, true),
  ).toThrow('schedule')
  const past = {
    ...draft,
    current: {
      ...original,
      sessions: [{ starts_at: at.replace('2027', '2017'), ends_at: '2017-01-02T10:00:00Z' }],
    },
  }
  expect(() =>
    changePayload(
      past,
      { ...form, mode: 'correction', slots: [{ start: '2037-01-01T10:00', end: '2037-01-01T11:00' }] },
      true,
    ),
  ).toThrow('started')
})
it('only sends permitted fields, enforces direct correction modes and binds creation to version zero', async () => {
  const item = { ...candidate, current: { ...original, location_hidden: true } }
  const draft = {
    ...createForm(item),
    reason: 'Online Schulung',
    location: 'https://example.invalid/other',
    amount: '209',
  }
  const rpc = vi.fn().mockResolvedValue(id)
  await saveChange(rpc, item, draft, false, staff)
  expect(rpc).toHaveBeenCalledWith('save_assignment_change', {
    p_id: null,
    p_claim_id: claim,
    p_payload: { reason: draft.reason, changes: { scope: original.scope, cancel: false } },
    p_expected_version: 0,
    p_request_id: staff,
  })
  expect(() => changePayload(candidate, { ...draft, mode: 'fee' }, true)).toThrow('denied')
  expect(() =>
    changePayload(candidate, { ...draft, location: 'https://user:pass@example.invalid/' }, true),
  ).toThrow('location')
  const corrected = changePayload(
    { ...item, can_direct_fee_correct: true },
    { ...draft, mode: 'fee', unit: 'fixed_total', total: '312,50' },
    true,
  )
  expect(corrected.changes).toEqual({
    direct_fee_correction: true,
    amount: 312.5,
    total_amount: 312.5,
    rate_unit: 'fixed_total',
  })
})
