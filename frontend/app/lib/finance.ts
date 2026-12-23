import { z } from 'zod'

import { currencyCodes as financeCurrencies } from '../../shared/courses/currencies'
export { financeCurrencies }
const currency = z.enum(financeCurrencies)
const amount = z.string().regex(/^(0|[1-9]\d*)(\.\d{1,2})?$/)
const balances = z.object({ currency, invoiced: amount, paid: amount, outstanding: amount })
const overview = z.object({
  totals: z.array(balances).max(financeCurrencies.length),
  months: z.array(balances.extend({ month: z.string().regex(/^\d{4}-(0[1-9]|1[0-2])$/) })).max(48),
})
export type FinanceOverview = z.infer<typeof overview>
export type FinanceMode = 'personal' | 'staff'
export type FinanceError = 'denied' | 'unavailable'

export function financeModes(roles: unknown, access: unknown, permissions: readonly string[]): FinanceMode[] {
  const account = z.array(z.string()).parse(roles)
  const { can_manage_finance } = z.object({ can_manage_finance: z.boolean() }).parse(access)
  const modes: FinanceMode[] = []
  if (account.some((role) => role === 'lecturer' || role === 'senior_lecturer')) modes.push('personal')
  if (
    can_manage_finance &&
    permissions.includes('finance.manage') &&
    account.some((role) => role === 'admin' || role === 'owner' || role === 'management')
  )
    modes.push('staff')
  return modes
}

export function financeError(error: unknown): FinanceError {
  const code = error && typeof error === 'object' && 'code' in error ? error.code : null
  return (error instanceof Error && error.message === 'session_changed') ||
    (error && typeof error === 'object' && 'status' in error && [401, 403].includes(Number(error.status))) ||
    code === '42501' ||
    code === 'PT403' ||
    code === 'PT401'
    ? 'denied'
    : 'unavailable'
}

export function financeOverview(data: unknown) {
  const parsed = overview.parse(data)
  const currencies = new Set(parsed.totals.map((item) => item.currency))
  if (
    currencies.size !== parsed.totals.length ||
    parsed.months.some((row) => !currencies.has(row.currency)) ||
    new Set(parsed.months.map((row) => row.currency + row.month)).size !== parsed.months.length
  )
    throw new Error('FINANCE_TOTALS_INVALID')
  return parsed
}

const unbounded = z.enum(['infinity', '-infinity'])
const date = z.union([z.iso.date(), unbounded])
const instant = z.union([z.iso.datetime({ offset: true }), unbounded])
const status = z.enum(['submitted', 'approved', 'paid', 'rejected', 'cancelled'])
export const financeStatuses: Record<z.infer<typeof status>, string> = {
  submitted: 'Eingereicht',
  approved: 'Freigegeben',
  paid: 'Bezahlt',
  rejected: 'Abgelehnt',
  cancelled: 'Storniert',
}
const invoice = z.object({
  id: z.uuid(),
  user_id: z.uuid(),
  user_name: z.string(),
  number: z.string(),
  currency,
  status,
  total_amount: z.number().nonnegative(),
  paid_amount: z.number().nonnegative(),
  document_id: z.uuid().optional(),
  document_version_id: z.uuid().optional(),
  claim_ids: z.array(z.uuid()).optional(),
  note: z.string().max(2000).optional(),
  labels: z.array(z.string()).optional(),
  issued_on: date,
  due_on: date,
  created_at: instant,
})
const continuation = z.object({
  rank: z.literal(0),
  due: z.literal('0001-01-01'),
  created_at: instant,
  id: z.uuid(),
})
export const financeLimit = 40
const pageSchema = z.object({
  items: z.array(invoice).max(financeLimit),
  next_cursor: continuation.nullable(),
})
export type FinanceInvoice = z.infer<typeof invoice>
export type FinanceCursor = z.infer<typeof continuation>
export type FinanceFilters = { search: string; status: string; currency: string }

export function invoiceRequest(mode: FinanceMode, filters: FinanceFilters, cursor: FinanceCursor | null) {
  const validated = z
    .object({
      search: z.string().trim().max(160),
      status: status.or(z.literal('')),
      currency: currency.or(z.literal('')),
    })
    .parse(filters)
  return {
    p_all: mode === 'staff',
    p_today: null,
    p_filters: validated,
    p_cursor: cursor,
    p_limit: financeLimit,
  }
}

export function invoicePage(
  data: unknown,
  actor: string,
  mode: FinanceMode,
  previous: FinanceInvoice[] = [],
) {
  const page = pageSchema.parse(data)
  const seen = new Set(previous.map((item) => item.id))
  for (const row of page.items) {
    if (mode === 'personal' && row.user_id !== actor) throw new Error('FINANCE_ACTOR_MISMATCH')
    if (seen.has(row.id)) throw new Error('FINANCE_ROW_DUPLICATE')
    seen.add(row.id)
  }
  const last = page.items.at(-1)
  if (
    page.next_cursor &&
    (page.next_cursor.id !== last?.id || page.next_cursor.created_at !== last.created_at)
  )
    throw new Error('FINANCE_CURSOR_MISMATCH')
  return page
}

const formats = new Map(
  financeCurrencies.map((code) => [
    code,
    new Intl.NumberFormat('de-DE', { style: 'currency', currency: code }),
  ]),
)
export function money(value: number | string, code: (typeof financeCurrencies)[number]) {
  const fmt = formats.get(code)!
  if (typeof value === 'number') return fmt.format(value)
  // Preserve the exact string totals even above the JavaScript safe integer range.
  const [whole, fraction = ''] = value.split('.')
  return fmt
    .formatToParts(whole === '-0' ? -0 : BigInt(whole!))
    .map((part) => (part.type === 'fraction' ? fraction.padEnd(2, '0') : part.value))
    .join('')
}
export function invoiceDate(value: string) {
  if (value === 'infinity' || value === '-infinity') return 'Unbefristet'
  return value.split('-').reverse().join('.')
}

export function linkedInvoice(data: unknown, actor: string, mode: FinanceMode, invoiceId: string) {
  const rows = z.array(invoice).max(1).parse(data)
  if (rows.some((item) => item.id !== invoiceId || (mode === 'personal' && item.user_id !== actor)))
    throw new Error('FINANCE_RECORD_MISMATCH')
  return rows
}
