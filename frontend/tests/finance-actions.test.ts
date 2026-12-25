import { describe, it, expect, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  dueDate,
  invoiceQuote,
  readyInvoices,
  requestKey,
  submission,
  submitInvoice,
  reviewInvoice,
  recordPayment,
  voidPayment,
  paymentRequest,
  reviewRequest,
} from '../app/lib/finance-actions'
import {
  pendingWithdrawals,
  decideWithdrawal,
  readBoard,
  transition,
  moveRequest,
  type Offer,
} from '../app/lib/job-board'
import { uploadDocument } from '../app/lib/document-upload'
const actor = '22ad2ff3-f8ae-49be-95e3-ae552c52be62'
const job = '7ae903a3-b653-436a-9b99-197510f09acf'
const claim = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a'
const version = '3c3cf8cb-ee75-4115-b275-6282448d1640'
const at = '2025-03-04T10:00:00Z'
const row = {
  claim_id: claim,
  invoice_id: null,
  job_id: job,
  lecturer_id: actor,
  title: 'Kurs',
  lecturer_name: 'Test',
  currency: 'EUR' as const,
  total_amount: 155,
  stage: 'completed' as const,
  invoice_eligible_at: at,
  invoice_review_required: false,
  invoice_review_status: null,
  invoice_review_note: null,
}
const invoice = {
  id: job,
  user_id: actor,
  user_name: 'Ada',
  number: '1',
  currency: 'EUR' as const,
  status: 'submitted' as const,
  total_amount: 155,
  paid_amount: 0,
  issued_on: '2026-03-04',
  due_on: '2026-03-14',
  created_at: at,
  document_id: claim,
  document_version_id: version,
}
const card: Offer = {
  id: job,
  title: 'Kurs',
  status: 'draft',
  can_transition: true,
  confirmed_count: 0,
  assigned_lecturers: [],
  capacity: 1,
  version: 4,
}
function fixture(patch: Record<string, unknown> = {}) {
  const data: Record<string, unknown> = {
    session_directory: ['admin', 'lecturer'],
    commercial_access: { can_submit_invoice: true, can_manage_finance: true },
    job_board: [card],
    manage_job_offer: job,
    finance_earnings_snapshot: [row],
    invoice_series_records: [],
    submit_invoice: job,
    invoice_record: [invoice],
    review_invoice: null,
    record_invoice_payment: version,
    ...patch,
  }
  const session = { user: { id: actor }, access_token: 'example' } as Session
  const rpc = vi.fn((...[name]: [string, unknown]) => ({
    setHeader: (key: string, value: string) => {
      expect([key, value]).toEqual(['Authorization', 'Bearer example'])
      return {
        async abortSignal() {
          return { data: data[name], error: null }
        },
      }
    },
  }))
  const getSession = vi.fn(async () => ({ data: { session } }))
  const client = { rpc, auth: { getSession } } as unknown as SupabaseClient
  return {
    ctx: {
      client,
      session,
      signal: new AbortController().signal,
      permissions: ['jobs.manage', 'finance.manage'],
    },
    rpc,
    getSession,
  }
}
describe('Auftragsboard', () => {
  it('pins revision, capability and retry identity while disallowing manual assignment', async () => {
    const { ctx, rpc } = fixture()
    expect(await readBoard(ctx)).toEqual([card])
    expect(() => moveRequest(card, 'filled')).toThrow()
    expect(() => moveRequest({ ...card, can_transition: false }, 'published')).toThrow()
    expect(() => moveRequest({ ...card, confirmed_count: 1 }, 'archived')).toThrow()
    const move = moveRequest(card, 'published')
    expect(moveRequest(card, 'published', move)).toBe(move)
    await transition(ctx, move)
    expect(rpc).toHaveBeenLastCalledWith('manage_job_offer', {
      p_job_id: job,
      p_expected_version: 4,
      p_payload: {},
      p_request_id: move.key,
      p_action: 'published',
    })
  })
  it.each([
    { permissions: [] as string[] },
    { job_board: [{ ...card, version: 5 }] },
    { job_board: [{ ...card, can_transition: false }] },
    { job_board: [card, card] },
  ])('never submits unavailable transitions %o', async (patch) => {
    const { ctx, rpc } = fixture(patch)
    const caller = patch.permissions !== undefined ? { ...ctx, permissions: patch.permissions } : ctx
    await expect(transition(caller, moveRequest(card, 'published'))).rejects.toThrow()
    expect(rpc.mock.calls.map(([name]) => name)).not.toContain('manage_job_offer')
  })
})
describe('Rechnungsfreigabe', () => {
  const draft = { number: ' R-1 ', issued: '2026-02-02', due: '', claims: [claim] }
  const pdf = { name: 'a.pdf', owner: actor, version }
  const payload = submission(draft, pdf, actor)
  it('uses 30 calendar days and only accepts a valid issue and due interval', () => {
    expect(dueDate('2028-02-02', '')).toBe('2028-03-03')
    expect(dueDate('2027-02-29', '')).toBe('')
    expect(dueDate('2027-02-02', '2027-02-01')).toBe('')
    expect(() => submission(draft, { ...pdf, owner: job }, actor)).toThrow()
    expect(() => submission({ ...draft, claims: [claim, claim] }, pdf, actor)).toThrow()
  })
  it('requires an eligible unbilled own claim and consistent currency', () => {
    expect(readyInvoices([row], [], actor)).toEqual([row])
    expect(readyInvoices([row], [{ claim_id: claim }], actor)).toEqual([])
    expect(
      readyInvoices(
        [
          { ...row, invoice_id: version },
          { ...row, lecturer_id: job },
          { ...row, invoice_review_required: true },
          { ...row, invoice_eligible_at: null },
          { ...row, total_amount: 0 },
        ],
        [],
        actor,
      ),
    ).toEqual([])
    expect(invoiceQuote([row, { ...row, claim_id: job, currency: 'USD' }], [job, claim])).toBeNull()
    expect(invoiceQuote([row], [claim])?.total).toBe(155)
  })
  it('requires a clean personal PDF with the selected owner', async () => {
    const { ctx } = fixture()
    const file = new File(['%PDF-1.6'], 'rechnung.pdf', { type: 'application/pdf' })
    const doc = {
      id: job,
      status: 'clean',
      kind: 'invoice',
      scope: 'personal',
      owner_id: actor,
      current_version_id: version,
    }
    const fetch = vi.fn<(url: URL, init: RequestInit) => Promise<Response>>(async () =>
      Response.json({ document: doc }),
    )
    vi.stubGlobal('fetch', fetch)
    const upload = (selected: File) =>
      uploadDocument(
        ctx.client,
        ctx.session,
        { supabaseUrl: 'https://example.invalid', supabasePublishableKey: 'public' },
        { scope: 'personal', kind: 'invoice' },
        selected,
        job,
        ctx.signal,
      )
    try {
      await expect(upload(new File(['x'], 'a.txt'))).rejects.toThrow('file_type')
      await expect(upload(file)).resolves.toMatchObject(doc)
      expect(Object.fromEntries(fetch.mock.calls[0]![1].body as FormData)).toMatchObject({
        scope: 'personal',
        kind: 'invoice',
        client_id: job,
      })
      fetch.mockResolvedValueOnce(Response.json({ document: { ...doc, owner_id: job } }))
      await expect(upload(file)).rejects.toThrow()
    } finally {
      vi.unstubAllGlobals()
    }
  })
  it('submits the exact clean version and binds retries to unchanged inputs', async () => {
    const { ctx, rpc } = fixture()
    const attempt = requestKey(payload)
    expect(requestKey(payload, attempt)).toBe(attempt)
    expect(requestKey({ ...payload, p_number: '2' }, attempt)).not.toBe(attempt)
    await expect(submitInvoice(ctx, draft, pdf, [row], attempt)).resolves.toBe(job)
    expect(rpc).toHaveBeenLastCalledWith('submit_invoice', {
      p_number: 'R-1',
      p_document_version_id: version,
      p_issued_on: '2026-02-02',
      p_due_on: '2026-03-04',
      p_claim_ids: [claim],
      p_client_id: attempt.key,
    })
  })
  it.each([
    { commercial_access: { can_submit_invoice: false, can_manage_finance: false } },
    { finance_earnings_snapshot: [{ ...row, total_amount: 160 }] },
    { invoice_series_records: [{ claim_id: claim }] },
  ])('blocks stale or forbidden submissions %o', async (patch) => {
    const { ctx, rpc } = fixture(patch)
    await expect(submitInvoice(ctx, draft, pdf, [row], requestKey(payload))).rejects.toThrow()
    expect(rpc.mock.calls.map(([name]) => name)).not.toContain('submit_invoice')
  })
  it('checks status, exact version, permissions and immutable payment state before review', async () => {
    const { ctx, rpc } = fixture()
    await reviewInvoice(ctx, invoice, 'approved', ' ok ')
    expect(rpc).toHaveBeenLastCalledWith('review_invoice', {
      p_invoice_id: job,
      p_status: 'approved',
      p_note: 'ok',
    })
    expect(() => reviewRequest(invoice, 'paid', '')).toThrow()
    expect(() => reviewRequest({ ...invoice, paid_amount: 1 }, 'cancelled', '')).toThrow()
    await expect(reviewInvoice({ ...ctx, permissions: [] }, invoice, 'approved', '')).rejects.toThrow(
      'invoice_denied',
    )
    await expect(
      reviewInvoice(ctx, { ...invoice, document_version_id: job }, 'approved', ''),
    ).rejects.toThrow('invoice_changed')
    expect(rpc.mock.calls.filter(([name]) => name === 'review_invoice')).toHaveLength(1)
  })
  it('rejects excessive payments and sends original-currency partial payments exactly once', async () => {
    const current = { ...invoice, status: 'approved' as const, paid_amount: 125.99 }
    const { ctx, rpc } = fixture({ invoice_record: [current] })
    expect(() => paymentRequest(current, '29,02', at, '')).toThrow()
    const attempted = requestKey(paymentRequest(current, '29,01', at, 'Test'))
    await recordPayment(ctx, current, '29,01', at, 'Test', attempted)
    expect(rpc).toHaveBeenLastCalledWith('record_invoice_payment', {
      p_paid_at: '2025-03-04T10:00:00.000Z',
      p_amount: 29.01,
      p_invoice_id: job,
      p_reference: 'Test',
      p_client_id: attempted.key,
    })
  })
})

it('requires a current active payment on this invoice and a non-empty reversal reason', async () => {
  const payment = {
    id: version,
    amount: 20,
    currency: 'EUR' as const,
    paid_at: at,
    reference: 'TEST',
    voided_at: null,
    void_reason: null,
  }
  const { ctx, rpc } = fixture({ invoice_payments: [payment], void_invoice_payment: null })
  await expect(voidPayment(ctx, invoice, payment, ' ')).rejects.toThrow()
  await expect(voidPayment(ctx, invoice, { ...payment, amount: 21 }, 'Korrektur')).rejects.toThrow(
    'invoice_changed',
  )
  await voidPayment(ctx, invoice, payment, ' Korrektur ')
  expect(rpc).toHaveBeenLastCalledWith('void_invoice_payment', {
    p_payment_id: version,
    p_reason: 'Korrektur',
  })
  expect(rpc.mock.calls.filter(([name]) => name === 'void_invoice_payment')).toHaveLength(1)
})

it('allows managers to review only pending, authorized withdrawals from other users', async () => {
  const row = {
    id: version,
    claim_id: claim,
    job_id: job,
    lecturer_id: claim,
    job_title: 'Test',
    lecturer_name: 'Ada',
    can_review: true,
    status: 'pending',
    created_at: at,
    reason: 'Termin',
  }
  const { ctx, rpc } = fixture({
    assignment_withdrawals: {
      can_review: true,
      items: [
        row,
        { ...row, lecturer_id: actor },
        { ...row, can_review: false },
        { ...row, status: 'approved' },
      ],
    },
    review_assignment_withdrawal: { id: version, status: 'approved' },
  })
  expect((await pendingWithdrawals(ctx)).items).toEqual([row])
  await expect(decideWithdrawal(ctx, row, true, 'ok', actor)).rejects.toThrow()
  await expect(
    decideWithdrawal(ctx, { ...row, lecturer_id: actor }, true, 'freigeben', actor),
  ).rejects.toThrow('board_stale')
  await decideWithdrawal(ctx, row, true, 'freigeben', actor)
  expect(rpc).toHaveBeenLastCalledWith('review_assignment_withdrawal', {
    p_withdrawal_id: version,
    p_approve: true,
    p_reason: 'freigeben',
    p_request_id: actor,
  })
})
