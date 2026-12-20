import { describe, expect, it } from 'vitest'
import {
  jobCustomer,
  jobError,
  jobId,
  jobMode,
  jobTime,
  jobTotal,
  parseJob,
  parseJobs,
} from '../app/lib/jobs'

const id = 'a1000000-0000-4000-8000-000000000001'
const other = 'a1000000-0000-4000-8000-000000000002'
const first = '2027-01-02T08:30:00.123456Z'
const item = {
  id,
  title: 'Linux',
  description: 'Grundlagen',
  status: 'published',
  customer_hidden: true,
  customer_name: 'Beispiel',
  total_amount: null,
  currency: 'EUR',
  delivery_type: 'online',
  delivery_summary: { mode: 'hybrid' },
  location: '',
  time_zone: 'Europe/Berlin',
  first_starts_at: first,
  session_count: 1,
}
const cursor = { id, number: '1800000000.123456', text: 'linux', urgent: false, fingerprint: 'a'.repeat(32) }
const page = { items: [item], has_more: true, next_cursor: cursor }
const session = { id: other, job_id: id, starts_at: first, ends_at: '2027-01-02T10:00:00Z' }
const details = {
  ...item,
  job_sessions: [session],
  capacity: 1,
  open_positions: 1,
  confirmed_count: 0,
  claim_deadline: null,
  requires_contract: false,
  terms: '',
}

describe('job discovery and exact detail', () => {
  it('preserves the server cursor and rejects mismatched or duplicate pages', () => {
    const result = parseJobs(page, [])
    expect(result.next_cursor).toEqual(cursor)
    expect(() => parseJobs(page, result.items)).toThrow()
    expect(() => parseJobs({ ...page, next_cursor: null }, [])).toThrow()
    expect(() => parseJobs({ ...page, next_cursor: { ...cursor, id: other } }, [])).toThrow()
    expect(parseJobs({ items: [], has_more: false, next_cursor: null }, []).items).toEqual([])
  })

  it('never renders protected amounts or customer names and preserves a real zero', () => {
    const parsed = parseJob(details, id)
    expect(jobCustomer(parsed)).toBe('')
    expect(jobTotal(parsed)).toBeNull()
    expect(jobTotal({ ...parsed, total_amount: 0 })).toContain('0,00')
    expect(jobTotal({ ...parsed, total_amount: 325, company_internal: true })).toBeNull()
    expect(jobTotal({ ...parsed, total_amount: 325, dispatch_only: true })).toBeNull()
    expect(jobCustomer({ ...parsed, customer_hidden: false, dispatch_only: true })).toBe('')
  })

  it('checks exact deep links and ownership and order of each time interval', () => {
    expect(jobId(id.toUpperCase())).toBe(id)
    expect(jobId([id, other])).toBeUndefined()
    expect(jobId('invalid')).toBeUndefined()
    expect(() => parseJob(details, other)).toThrow()
    expect(() => parseJob({ ...details, job_sessions: [{ ...session, job_id: other }] }, id)).toThrow()
    expect(() => parseJob({ ...details, job_sessions: [{ ...session, ends_at: first }] }, id)).toThrow()
    expect(() => parseJob({ ...details, time_zone: 'Unknown/Zone' }, id)).toThrow()
    expect(jobMode(parseJob(details, id))).toBe('Hybrid')
    expect(jobTime(item.time_zone, first)).toContain('09:30')
    expect(jobError({ code: '42501' })).toBe('denied')
    expect(jobError(new Error('timeout'))).toBe('unavailable')
  })
})
