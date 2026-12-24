import { describe, expect, it } from 'vitest'
import {
  financeModes,
  financeOverview,
  invoicePage,
  invoiceRequest,
  money,
  invoiceDate,
  financeError,
} from '../app/lib/finance'

const actor = 'be672220-50b6-404b-9710-df92d2e8c95c'
const id = '045360e7-cb22-42d2-8d55-11fc4d8745f3'
const details = { can_manage_finance: true }
const invoice = {
  id,
  user_id: actor,
  user_name: 'Dozent',
  number: '2026-004',
  total_amount: 120.03,
  paid_amount: 70.02,
  status: 'approved',
  currency: 'EUR',
  issued_on: '2026-09-10',
  due_on: '2026-10-10',
  created_at: '2026-09-10T12:30:45.123456+00:00',
}
const cursor = { rank: 0 as const, due: '0001-01-01' as const, created_at: invoice.created_at, id }
const totals = { currency: 'EUR', invoiced: '120.03', paid: '70.02', outstanding: '50.01' }

describe('Finanzübersicht', () => {
  it('requires management role, finance permission and commercial access together', () => {
    expect(financeModes(['client'], details, ['finance.manage'])).toEqual([])
    expect(financeModes(['admin'], details, ['finance.gross.read'])).toEqual([])
    expect(financeModes(['admin'], { can_manage_finance: false }, ['finance.manage'])).toEqual([])
    expect(financeModes(['management'], details, ['finance.manage'])).toEqual(['staff'])
    expect(financeModes(['senior_lecturer', 'admin'], details, ['finance.manage'])).toEqual([
      'personal',
      'staff',
    ])
    expect(financeModes(['lecturer'], { can_manage_finance: false }, [])).toEqual(['personal'])
    expect(() => financeModes(['admin'], {}, ['finance.manage'])).toThrow()
  })

  it('uses the exact immutable creation-order cursor and refuses unexpected filters', () => {
    const filters = { search: ' 2026 ', currency: 'EUR', status: 'approved' }
    expect(invoiceRequest('personal', filters, cursor)).toEqual({
      p_all: false,
      p_today: null,
      p_filters: { ...filters, search: '2026' },
      p_limit: 40,
      p_cursor: cursor,
    })
    expect(invoiceRequest('staff', filters, null).p_all).toBe(true)
    expect(() => invoiceRequest('staff', { ...filters, status: 'unknown' }, null)).toThrow()
    expect(() => invoiceRequest('staff', { ...filters, search: 'a'.repeat(161) }, null)).toThrow()
  })

  it('rejects foreign personal invoices, duplicates and incorrect cursor positions', () => {
    const data = { items: [invoice], next_cursor: cursor }
    const first = invoicePage(data, actor, 'personal')
    expect(first.next_cursor).toEqual(cursor)
    expect(() => invoicePage(data, id, 'personal')).toThrow()
    expect(invoicePage(data, id, 'staff').items).toHaveLength(1)
    expect(() => invoicePage(data, actor, 'personal', first.items)).toThrow()
    expect(() => invoicePage({ ...data, next_cursor: { ...cursor, id: actor } }, actor, 'personal')).toThrow()
    expect(() => invoicePage({ ...data, next_cursor: { ...cursor, rank: 1 } }, actor, 'personal')).toThrow()
  })

  it('keeps currencies separate and preserves exact monetary strings', () => {
    const data = {
      totals: [totals, { ...totals, currency: 'USD' }],
      months: [{ ...totals, month: '2026-09' }],
    }
    expect(financeOverview(data).totals).toHaveLength(2)
    expect(() => financeOverview({ ...data, totals: [totals, totals] })).toThrow()
    expect(() => financeOverview({ ...data, totals: [{ ...totals, paid: '1.234' }] })).toThrow()
    expect(money('9007199254740993.09', 'EUR')).toContain('9.007.199.254.740.993,09')
    expect(money('1.2', 'CHF')).toContain('1,20')
    expect(invoiceDate('2026-12-01')).toBe('01.12.2026')
    expect(financeError({ code: '42501' })).toBe('denied')
    expect(financeError({ code: 'PGRST301' })).toBe('denied')
    expect(financeError({ code: 'PT401' })).toBe('denied')
  })
})
