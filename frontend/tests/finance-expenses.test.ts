import { afterEach, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  expenseActions,
  expenseCsv,
  expenseEditor,
  expensePayload,
  expenseQuery,
  expenses,
  filters,
  saveExpense,
  type Expense,
} from '../app/lib/finance-expenses'
import { uploadDocument } from '../app/lib/document-upload'
import { retries } from '../app/lib/request-key'
const uuid = () => crypto.randomUUID(),
  actor = uuid(),
  claim = uuid(),
  invoice = uuid()
const row: Expense = {
  id: uuid(),
  claim_id: claim,
  lecturer_id: uuid(),
  lecturer_name: 'Test',
  customer_id: null,
  customer_name: null,
  course_id: null,
  session_id: null,
  session_starts_at: null,
  state: 'submitted',
  revision: 4,
  category: 'travel',
  spent_on: '2026-03-05',
  description: 'Reise',
  currency: 'EUR',
  requested_amount: '88.45',
  approved_amount: null,
  receipt_version_id: uuid(),
  receipt_name: 'Beleg.pdf',
  review_note: '',
  invoice_id: null,
  invoice_number: null,
  invoice_state: null,
  paid_on: null,
  payment_reference: null,
  title: '=kurs',
}
const f = { ...filters(), p_from: '2026-01-01', p_through: '2026-12-31' }
afterEach(() => vi.unstubAllGlobals())
it('scopes filters to the account, caps the range, rejects mismatches and escapes authored CSV', async () => {
  expect(expenseQuery('personal', f)).toEqual({
    p_staff: false,
    p_from: f.p_from,
    p_through: f.p_through,
    p_state: null,
    p_currency: null,
    p_assignment: null,
    p_lecturer: null,
    p_customer: null,
    p_course: null,
  })
  expect(() => expenseQuery('personal', { ...f, p_lecturer: actor })).toThrow('denied')
  expect(() => expenseQuery('staff', { ...f, p_through: '2027-01-02' })).toThrow('period')
  const rpc = vi.fn().mockResolvedValue({ items: [row], totals: [] })
  await expect(expenses(rpc, 'personal', actor, f)).rejects.toThrow('denied')
  await expect(expenses(rpc, 'staff', actor, { ...f, p_state: 'approved' })).rejects.toThrow('denied')
  expect(expenseCsv([row])).toContain("'=kurs")
})
it('prevents self-review and rejects forged invoice links and partial approvals without a reason', async () => {
  expect(expenseActions('staff', row.lecturer_id, row)).toEqual([])
  const rpc = vi.fn().mockResolvedValueOnce([{ id: invoice, number: 'RE-1' }])
  const edit = await expenseEditor(rpc, 'staff', actor, row)
  edit.draft.amount = '88.46'
  expect(() => expensePayload(edit)).toThrow()
  edit.draft.amount = '88,4'
  expect(() => expensePayload(edit)).toThrow()
  edit.draft.invoice = uuid()
  edit.draft.note = ' Kürzung '
  expect(() => expensePayload(edit)).toThrow()
  edit.draft.invoice = invoice
  rpc.mockResolvedValue({ id: row.id, state: 'approved', revision: 5 })
  await saveExpense(rpc, edit, retries())
  expect(rpc).toHaveBeenLastCalledWith('lecturer_expense_action', {
    p_action: 'approve',
    p_expense_id: row.id,
    p_expected_revision: 4,
    p_payload: { invoice_id: invoice, amount: '88.4', note: 'Kürzung' },
    p_request_id: expect.any(String),
  })
  rpc.mockResolvedValue({ id: row.id, state: 'approved', revision: 4 })
  await expect(saveExpense(rpc, edit, retries())).rejects.toThrow('stale')
})
it('corrects only the original assignment and preserves an existing scanned version', async () => {
  const original = { ...row, state: 'correction' as const, lecturer_id: actor }
  const edit = await expenseEditor(vi.fn().mockResolvedValue([]), 'personal', actor, original)
  expect(expensePayload(edit)).toMatchObject({
    claim_id: claim,
    receipt_version_id: original.receipt_version_id,
  })
  edit.draft.claim = uuid()
  expect(() => expensePayload(edit)).toThrow()
})
it('accepts payment only for approved rows and never before the expense date', async () => {
  const edit = await expenseEditor(vi.fn().mockResolvedValue([]), 'staff', actor, {
    ...row,
    state: 'approved',
  })
  edit.draft.paid = '2026-01-01'
  edit.draft.reference = 'PAY-1'
  expect(() => expensePayload(edit)).toThrow()
  edit.draft.paid = '2026-04-04'
  expect(expensePayload(edit)).toEqual({ paid_on: edit.draft.paid, reference: 'PAY-1' })
})
it('uploads to the isolated receipt scope and requires a clean version owned by the actor', async () => {
  const session = { user: { id: actor }, access_token: 'test' } as Session,
    client = { auth: { getSession: async () => ({ data: { session } }) } } as unknown as SupabaseClient
  const config = { supabaseUrl: 'https://example.invalid', supabasePublishableKey: 'example' }
  const document = {
    id: uuid(),
    current_version_id: uuid(),
    owner_id: actor,
    kind: 'expense_receipt',
    scope: 'personal',
    status: 'clean',
  }
  const send = (name: string) =>
    uploadDocument(
      client,
      session,
      config,
      { scope: 'expense-receipt', kind: 'expense_receipt' },
      new File(['test'], name),
      claim,
      new AbortController().signal,
    )
  const fetch = vi.fn<(url: URL, options: RequestInit) => Promise<Response>>(async () =>
    Response.json({ document }),
  )
  vi.stubGlobal('fetch', fetch)
  await expect(send('receipt.txt')).rejects.toThrow('file_type')
  expect(fetch).not.toHaveBeenCalled()
  await expect(send('receipt.pdf')).resolves.toMatchObject(document)
  const [url, request] = fetch.mock.calls[0]!
  expect(url.search).toBe('?mode=expense-receipt')
  expect(Array.from((request.body as FormData).keys())).toEqual(['file', 'client_id'])
  document.owner_id = uuid()
  await expect(send('receipt.pdf')).rejects.toThrow()
})
