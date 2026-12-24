import { orderContext, orderWithdrawal, requestWithdrawal, validReason } from '../app/lib/order-inspector'
import { expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { canReadOrders, readAllocation, readOrderFiles, readOrders, orderDownload } from '../app/lib/orders'

const actor = '22ad2ff3-f8ae-49be-95e3-ae552c52be62'
const job = '7ae903a3-b653-436a-9b99-197510f09acf'
const claim = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a'
const other = '3c3cf8cb-ee75-4115-b275-6282448d1640'
const starts_at = '2026-03-01T10:00:00.123456Z'
const ends_at = '2026-03-01T12:00:00.123456Z'
const session = { user: { id: actor }, access_token: 'example' } as Session
const slot = { id: other, claim_id: claim, released_at: null, starts_at, ends_at }
const allocation = {
  id: claim,
  job_id: job,
  lecturer_id: actor,
  status: 'confirmed' as const,
  created_at: starts_at,
  terms_version: 4,
  assignment_sessions: [slot],
}
const file = {
  id: other,
  job_id: job,
  owner_id: other,
  scope: 'job_after' as const,
  status: 'clean',
  deleted_at: null,
  current_version_id: claim,
  created_at: starts_at,
  original_name: 'Kurs.pdf',
}
function fixture(...pages: unknown[]) {
  const signal = new AbortController().signal
  const headers = vi.fn()
  const rpc = vi.fn<(route: string, params: unknown) => unknown>(() => {
    const call = {
      setHeader: (key: string, value: string) => {
        headers(key, value)
        return call
      },
      abortSignal: async () => ({ data: pages.shift(), error: null }),
    }
    return call
  })
  const client = {
    rpc,
    auth: { getSession: async () => ({ data: { session }, error: null }) },
  } as unknown as SupabaseClient
  return { signal, client, rpc, headers }
}

it('reads upcoming assignments for the active lecturer with no history-page parameter', async () => {
  const { client, signal, rpc, headers } = fixture(['lecturer'], [{ job_id: job, jobs: { title: 'Kurs' } }])
  expect(await readOrders(client, session, [], null, signal)).toEqual([{ id: job, title: 'Kurs' }])
  expect(rpc.mock.calls).toEqual([
    ['session_directory', { p_lookup: 'roles', user: actor }],
    ['assignment_case_rows', { p_actor: actor }],
  ])
  expect(headers).toHaveBeenCalledWith('Authorization', 'Bearer example')
})
it('uses staff permissions and rejects an unrelated company before querying assignments', async () => {
  expect(canReadOrders(['admin'], [])).toBe(false)
  expect(canReadOrders(['admin'], ['jobs.manage'])).toBe(true)
  expect(canReadOrders(['client'], ['jobs.manage'])).toBe(true)
  expect(canReadOrders(['senior_lecturer'], [])).toBe(true)
  expect(canReadOrders(['client'], [])).toBe(false)
  const { client, signal, rpc } = fixture(['client'])
  await expect(readOrders(client, session, [], null, signal)).rejects.toMatchObject({
    code: '42501',
  })
  expect(rpc).toHaveBeenCalledOnce()
})
it('groups monthly assignment slots and excludes company-only jobs absent from owned titles', async () => {
  const item = { id: other, job_claims: { job_id: job }, starts_at, ends_at }
  const { client, signal, rpc } = fixture(
    ['lecturer', 'client'],
    { items: [item], has_more: true },
    {
      items: [
        { ...item, id: actor },
        { ...item, id: claim, job_claims: { job_id: other } },
      ],
      has_more: false,
    },
    [{ id: job, title: 'Own job' }],
  )
  expect(await readOrders(client, session, [], new Date(2026, 2, 1), signal)).toEqual([
    { id: job, title: 'Own job' },
  ])
  expect(rpc.mock.calls[2]?.[1]).toMatchObject({
    p_actor: actor,
    p_kind: 'assignments',
    p_after_at: starts_at,
    p_after_id: other,
  })
  expect(rpc.mock.calls[3]).toEqual(['assignment_job_titles', { p_job_ids: [job, other] }])
})
it.each([
  { status: 'cancelled' },
  { job_id: other },
  { lecturer_id: other },
  { assignment_sessions: [{ ...slot, claim_id: other }] },
  { assignment_sessions: [{ ...slot, released_at: starts_at }] },
  { assignment_sessions: [slot, slot] },
])('rejects invalid or released allocation %o', async (patch) => {
  const { client, signal, rpc } = fixture({ ...allocation, ...patch })
  await expect(readAllocation(client, session, job, signal)).rejects.toThrow()
  expect(rpc).toHaveBeenCalledOnce()
})
it('loads the selected confirmed assignment and binds a clean shared file to its exact owner and version', async () => {
  const { client, signal, rpc } = fixture(allocation, [file])
  const result = await readAllocation(client, session, job, signal)
  expect(await readOrderFiles(client, session, result, signal)).toEqual([file])
  expect(rpc.mock.calls[0]).toEqual(['my_job_allocation', { p_actor: actor, p_job_id: job }])
  expect(rpc.mock.calls[1]?.[1]).toMatchObject({ p_lookup: 'page', job })
  expect(orderDownload(result, file, actor)).toEqual({
    documentId: file.id,
    ownerId: other,
    expectedVersionId: claim,
  })
  expect(() => orderDownload(result, { ...file, status: 'quarantined' }, actor)).toThrow()
  expect(() => orderDownload(result, file, other)).toThrow()
})
it.each([{ job_id: other }, { scope: 'personal' }, { deleted_at: starts_at }])(
  'rejects an unrelated or deleted document %o',
  async (patch) => {
    const { client, signal } = fixture([{ ...file, ...patch }])
    await expect(readOrderFiles(client, session, allocation, signal)).rejects.toThrow()
  },
)
it('reads past the first document page with microsecond cursor and rejects repeated rows', async () => {
  const first = Array.from({ length: 250 }, (_, i) => ({
    ...file,
    id: 'cdc59fe9-b882-4e31-b24e-' + String(500 - i).padStart(12, '0'),
  }))
  const { client, signal, rpc } = fixture(first, [first[0]])
  await expect(readOrderFiles(client, session, allocation, signal)).rejects.toThrow('order_document')
  expect(rpc.mock.calls[1]?.[1]).toMatchObject({ job, before_at: starts_at, before_id: first[249]?.id })
})

it('displays only the actor-owned assignment timeline and refuses non-HTTPS dispatch links', () => {
  const row = {
    id: claim,
    lecturer_id: actor,
    status: 'confirmed',
    events: [{ created_at: starts_at, type: 'confirmed', reason: null }],
  }
  const otherRow = {
    ...row,
    id: other,
    lecturer_id: other,
    events: [{ created_at: starts_at, type: 'confirmed', reason: 'unrelated' }],
  }
  const data = { meeting_url: 'javascript:alert(0)', claims: [otherRow, row] }
  expect(orderContext(data, allocation)).toMatchObject({ meeting: undefined, events: [{ reason: null }] })
  expect(() => orderContext({ claims: [otherRow] }, allocation)).toThrow('order_changed')
  expect(() => orderContext({ claims: [row, row] }, allocation)).toThrow('order_changed')
})
it('keeps withdrawal decisions tied to the actor, exact claim, start and approval rules', async () => {
  const shown = { claim_id: claim, can_withdraw: true, requires_approval: true, starts_at }
  const snapshot = { claims: [shown], items: [] }
  expect(validReason('', true)).toBe(false)
  expect(validReason('', false)).toBe(true)
  expect(validReason('abc', false)).toBe(false)
  const { client, signal, rpc } = fixture(allocation, snapshot, { id: other, status: 'pending' })
  const reason = 'Schedule changed'
  const result = await requestWithdrawal({ client, session, signal }, allocation, shown, reason, other)
  expect(result.status).toBe('pending')
  expect(rpc).toHaveBeenLastCalledWith('request_assignment_withdrawal', {
    p_claim_id: claim,
    p_reason: reason,
    p_request_id: other,
  })
  const changed = fixture(allocation, { ...snapshot, claims: [{ ...shown, requires_approval: false }] })
  await expect(requestWithdrawal({ ...changed, session }, allocation, shown, reason, other)).rejects.toThrow(
    'order_changed',
  )
  expect(changed.rpc).toHaveBeenCalledTimes(2)
  expect(
    orderWithdrawal(
      {
        ...snapshot,
        items: [
          {
            id: other,
            claim_id: claim,
            job_id: job,
            lecturer_id: actor,
            status: 'pending',
            created_at: starts_at,
            reason,
            review_reason: null,
          },
        ],
      },
      allocation,
    ).capability,
  ).toBeUndefined()
})
it('allows management with jobs.manage to read orders', () => {
  expect(canReadOrders(['management'], ['jobs.manage'])).toBe(true)
  expect(canReadOrders(['management'], [])).toBe(false)
})
