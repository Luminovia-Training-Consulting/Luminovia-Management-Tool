import { it, expect, vi } from 'vitest'
import {
  decideEnquiry,
  enquiryInput,
  fetchEnquiries,
  fetchEnquiry,
  permittedActions,
  type Enquiry,
  type EnquiryContext,
} from '../app/lib/enquiry-desk'
import { requestKey, commandFailure } from '../app/lib/review-command'
import type { ScopedRpc } from '../app/lib/scoped-rpc'
const id = 'c199d208-bb73-4e31-bb11-0e1666f90da9'
const request = 'ef13bff4-b497-494f-b64e-fa8103f33391'
const at = '2027-01-02T09:00:00Z'
const row: Enquiry = {
  id,
  status: 'reviewing',
  version: 4,
  responsible_id: null,
  organisation_id: id,
  course_run_id: null,
  updated_at: at,
  received_at: at,
  history: [],
  payload: {
    company_name: 'Test',
    contact_name: 'Test',
    email: 'test@example.invalid',
    phone: '',
    topic: 'Vue',
    message: '',
    preferred_dates: '',
    duration: '',
    delivery_type: 'flexible',
    time_zone: 'Europe/Berlin',
    locale: 'de',
    privacy_notice_version: '1',
    consent: true,
  },
}
const context: EnquiryContext = {
  organisations: [{ id, label: 'Test' }],
  staff: [],
  templates: [],
  can_convert: true,
}
it('pins the reviewed version, does not confirm a wrong receipt and retains retry identity', async () => {
  const rpc = vi.fn().mockResolvedValueOnce(request).mockResolvedValue(id)
  const input = { action: 'note' as const, note: '  Details ', value: '' }
  const key = requestKey()
  const old = key([row.version, input])
  await expect(decideEnquiry(rpc, row, context, false, input, old)).rejects.toThrow('unexpected_receipt')
  const same = key([row.version, { ...input }])
  expect(same).toBe(old)
  expect(key([5, input])).not.toBe(old)
  expect(await decideEnquiry(rpc, row, context, false, input, same)).toBeNull()
  expect(rpc.mock.calls[0]).toEqual(rpc.mock.calls[1])
  expect(rpc).toHaveBeenCalledWith('manage_enquiry', {
    p_action: 'note',
    p_payload: { note: 'Details' },
    p_enquiry_id: id,
    p_expected_version: 4,
    p_request_id: old,
  })
})
it('enforces active customers, decisions, conversion rights and the current exact course link', async () => {
  const input = { action: 'convert' as const, note: '', value: '' }
  const rpc = vi.fn().mockResolvedValue({ id, revision: 2, state: 'editing', from_enquiry: true })
  for (const blocked of [
    { ...row, organisation_id: null },
    { ...row, status: 'closed' as const },
    { ...row, course_run_id: id },
  ])
    expect(permittedActions(blocked, context, true)).not.toContain('convert')
  expect(enquiryInput(row, context, false, input)).toBeNull()
  expect(enquiryInput(row, context, true, { ...input, action: 'link_customer', value: request })).toBeNull()
  expect(
    enquiryInput(row, context, true, { ...input, action: 'status', value: 'received', note: 'test' }),
  ).toBeNull()
  expect(
    enquiryInput({ ...row, status: 'converted', can_unlink_course: true, course_run_id: id }, context, true, {
      action: 'unlink_course',
      note: 'test',
      value: request,
    }),
  ).toEqual({ run_id: id, reason: 'test' })
  expect(await decideEnquiry(rpc, row, context, true, input, request)).toBe('/courses?creator=' + id)
  expect(rpc).toHaveBeenCalledWith('course_creator_draft_action', {
    p_action: 'start_enquiry',
    p_payload: { enquiry_id: id, version: 4 },
    p_expected_revision: 0,
    p_draft_id: request,
  })
})
it('rejects mismatched details and malformed continuation before rendering', async () => {
  await expect(fetchEnquiry((async () => row) as unknown as ScopedRpc, request)).rejects.toThrow('denied')
  await expect(
    fetchEnquiries((async () => ({ items: [], has_more: true, next_cursor: null })) as unknown as ScopedRpc, {
      term: '',
      status: '',
      cursor: null,
    }),
  ).rejects.toThrow('invalid_cursor')
  expect(commandFailure({ code: '40001' }).key).toBe('conflict')
  expect(commandFailure({ code: '42501' }).key).toBe('denied')
  expect(commandFailure({ status: 503 }).key).toBe('uncertain')
})
