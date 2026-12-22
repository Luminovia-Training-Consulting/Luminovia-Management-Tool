import type { JsonValue, LecturerExpenseReportInput } from '../../shared/generated/rust'
import { z } from 'zod'
import { financeCurrencies, type FinanceMode } from './finance'
import { csvText } from './finance-csv'
import { parseInvoiceAmountCents } from '../../shared/finance/invoice-input'
import {
  expenseCategories,
  expenseStates,
  expenseInvoicesSchema,
  expenseOptionsSchema,
  expenseReportSchema,
  expenseResultSchema,
  type Expense,
} from '../../shared/finance/expense-schema'
import type { ScopedRpc } from './scoped-rpc'
import type { Retry } from './request-key'
export { expenseCategories, expenseStates, type Expense }
export const expenseNames = {
  travel: 'Fahrtkosten',
  parking: 'Parken',
  accommodation: 'Übernachtung',
  meals: 'Verpflegung',
  materials: 'Material',
  other: 'Sonstiges',
  submitted: 'Eingereicht',
  correction: 'Korrektur',
  approved: 'Freigegeben',
  rejected: 'Abgelehnt',
  reimbursed: 'Erstattet',
}
export const actionNames = {
  submit: 'Einreichen',
  resubmit: 'Korrektur einreichen',
  correction: 'Korrektur anfordern',
  rejected: 'Ablehnen',
  approve: 'Freigeben',
  link: 'Rechnung zuordnen',
  reimburse: 'Erstattung erfassen',
}
type Action = keyof typeof actionNames
const uuid = z.uuid(),
  date = z.iso.date()
export const filters = () => ({
  p_state: '',
  p_currency: '',
  p_assignment: '',
  p_lecturer: '',
  p_customer: '',
  p_course: '',
})
export type ExpenseFilters = ReturnType<typeof filters> & { p_from: string; p_through: string }
export function expenseQuery(mode: FinanceMode, f: ExpenseFilters): LecturerExpenseReportInput {
  const staff = mode === 'staff',
    from = date.parse(f.p_from),
    through = date.parse(f.p_through)
  if (through < from || Date.parse(through) - Date.parse(from) >= 366 * 86400000) throw new Error('period')
  if (!staff && (f.p_lecturer || f.p_customer || f.p_course)) throw new Error('denied')
  return {
    p_staff: staff,
    p_from: from,
    p_through: through,
    p_state: f.p_state ? z.enum(expenseStates).parse(f.p_state) : null,
    p_currency: f.p_currency ? z.enum(financeCurrencies).parse(f.p_currency) : null,
    p_assignment: f.p_assignment ? uuid.parse(f.p_assignment) : null,
    p_lecturer: f.p_lecturer ? uuid.parse(f.p_lecturer) : null,
    p_customer: f.p_customer ? uuid.parse(f.p_customer) : null,
    p_course: f.p_course ? uuid.parse(f.p_course) : null,
  }
}
export async function expenses(rpc: ScopedRpc, mode: FinanceMode, actor: string, f: ExpenseFilters) {
  const report = expenseReportSchema.parse(await rpc('lecturer_expense_report', expenseQuery(mode, f)))
  if (
    report.items.some(
      (row) =>
        (mode === 'personal' && row.lecturer_id !== actor) ||
        row.spent_on < f.p_from ||
        row.spent_on > f.p_through ||
        (f.p_assignment && row.claim_id !== f.p_assignment) ||
        (f.p_currency && row.currency !== f.p_currency) ||
        (f.p_state && row.state !== f.p_state) ||
        (f.p_customer && row.customer_id !== f.p_customer) ||
        (f.p_course && row.course_id !== f.p_course) ||
        (f.p_lecturer && row.lecturer_id !== f.p_lecturer),
    )
  )
    throw new Error('denied')
  return report
}
export function expenseCsv(rows: Expense[]) {
  const fields = [
    'id',
    'claim_id',
    'title',
    'session_id',
    'lecturer_name',
    'customer_name',
    'course_id',
    'spent_on',
    'category',
    'state',
    'currency',
    'requested_amount',
    'approved_amount',
    'invoice_number',
    'invoice_state',
    'paid_on',
    'payment_reference',
  ] as const
  const header = [
    'expense_id',
    'assignment_id',
    'assignment',
    'session_id',
    'lecturer',
    'customer',
    'course_run_id',
    ...fields.slice(7),
  ]
  return csvText([header, ...rows.map((row) => fields.map((k) => row[k]))])
}
export function expenseActions(mode: FinanceMode, actor: string, row?: Expense): Action[] {
  if (mode === 'personal')
    return !row ? ['submit'] : row.lecturer_id === actor && row.state === 'correction' ? ['resubmit'] : []
  if (!row || row.lecturer_id === actor) return []
  if (row.state === 'submitted') return ['approve', 'correction', 'rejected']
  if (row.state === 'approved') return ['reimburse', 'link']
  return row.state === 'reimbursed' ? ['link'] : []
}
export async function expenseEditor(rpc: ScopedRpc, mode: FinanceMode, actor: string, row?: Expense) {
  const actions = expenseActions(mode, actor, row),
    action = actions[0]
  if (!action) throw new Error('denied')
  const options =
    mode === 'personal' ? expenseOptionsSchema.parse(await rpc('lecturer_expense_options', {})) : []
  if (row && mode === 'personal') {
    let item = options.find((o) => o.claim_id === row.claim_id)
    if (!item) {
      item = { claim_id: row.claim_id, title: row.title, sessions: [] }
      options.push(item)
    }
    if (row.session_id && row.session_starts_at && !item.sessions.some((s) => s.id === row.session_id))
      item.sessions.push({ id: row.session_id, starts_at: row.session_starts_at })
  }
  const invoices =
    mode === 'staff' && row
      ? expenseInvoicesSchema.parse(await rpc('lecturer_expense_invoices', { p_expense_id: row.id }))
      : []
  return {
    row,
    actions,
    options,
    invoices,
    draft: {
      action,
      claim: row?.claim_id ?? '',
      session: row?.session_id ?? '',
      category: row?.category ?? 'travel',
      spent: row?.spent_on ?? '',
      currency: row?.currency ?? 'EUR',
      description: row?.description ?? '',
      amount: row?.requested_amount ?? '',
      receipt: row?.receipt_version_id ?? '',
      name: row?.receipt_name ?? '',
      note: '',
      invoice: row?.invoice_id ?? '',
      paid: '',
      reference: '',
    },
  }
}
export type ExpenseEditor = Awaited<ReturnType<typeof expenseEditor>>
export function expensePayload(editor: ExpenseEditor): { [key: string]: JsonValue } {
  const { draft: d, row, actions, invoices, options } = editor
  if (!actions.includes(d.action)) throw new Error('denied')
  const amount = parseInvoiceAmountCents(d.amount),
    note = d.note.trim(),
    required = z.string().trim().min(1).max(1000)
  if (d.action === 'submit' || d.action === 'resubmit') {
    const option = options.find((o) => o.claim_id === d.claim)
    if (
      !amount ||
      !option ||
      (row && d.claim !== row.claim_id) ||
      (d.session && !option.sessions.some((s) => s.id === d.session))
    )
      throw new Error('invalid')
    return {
      claim_id: d.claim,
      session_id: d.session || null,
      category: z.enum(expenseCategories).parse(d.category),
      currency: z.enum(financeCurrencies).parse(d.currency),
      spent_on: date.parse(d.spent),
      description: required.parse(d.description),
      amount: d.amount.trim().replace(',', '.'),
      receipt_version_id: uuid.parse(d.receipt),
    }
  }
  if (!row) throw new Error('denied')
  if (d.action === 'reimburse') {
    if (date.parse(d.paid) < row.spent_on) throw new Error('invalid')
    return { paid_on: d.paid, reference: required.max(200).parse(d.reference) }
  }
  if (d.action === 'correction' || d.action === 'rejected') return { note: required.parse(note) }
  const invoice_id = d.invoice || null
  if (invoice_id && !invoices.some((i) => i.id === invoice_id)) throw new Error('invalid')
  if (d.action === 'link') return { invoice_id }
  const maximum = parseInvoiceAmountCents(row.requested_amount)
  if (!amount || !maximum || amount > maximum || note.length > 1000 || (amount < maximum && !note))
    throw new Error('invalid')
  return { amount: d.amount.trim().replace(',', '.'), note, invoice_id }
}
export async function saveExpense(rpc: ScopedRpc, editor: ExpenseEditor, key: Retry) {
  const {
    row,
    draft: { action },
  } = editor
  const args = {
    p_action: action,
    p_expense_id: row?.id ?? null,
    p_expected_revision: row?.revision ?? 0,
    p_payload: expensePayload(editor),
  }
  const result = expenseResultSchema.parse(
    await rpc('lecturer_expense_action', { ...args, p_request_id: key(args) }),
  )
  const state = {
    submit: 'submitted',
    resubmit: 'submitted',
    reimburse: 'reimbursed',
    link: row?.state,
    approve: 'approved',
    correction: 'correction',
    rejected: 'rejected',
  }[action]
  if (
    (row && row.id !== result.id) ||
    result.revision !== args.p_expected_revision + 1 ||
    result.state !== state
  )
    throw new Error('stale')
  return result
}
