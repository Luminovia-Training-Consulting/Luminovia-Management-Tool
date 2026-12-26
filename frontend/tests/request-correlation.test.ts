import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  clearRecentErrorRequestId,
  formatErrorWithRequestId,
  getRecentErrorRequestId,
  normalizeRequestId,
  recordErrorRequestId,
  recordResponseRequestId,
} from '../app/lib/request-correlation'
import { extractRequestId } from '../app/lib/read-retry'

afterEach(() => {
  clearRecentErrorRequestId()
  vi.useRealTimers()
})

describe('request-correlation helpers', () => {
  it('validates opaque request IDs and rejects invalid input', () => {
    expect(normalizeRequestId('42')).toBe('42')
    expect(normalizeRequestId('  req_abc-123  ')).toBe('req_abc-123')
    expect(normalizeRequestId('a'.repeat(64))).toBe('a'.repeat(64))

    expect(normalizeRequestId('')).toBeUndefined()
    expect(normalizeRequestId('   ')).toBeUndefined()
    expect(normalizeRequestId('a'.repeat(65))).toBeUndefined()
    expect(normalizeRequestId('bad id')).toBeUndefined()
    expect(normalizeRequestId('bad\nid')).toBeUndefined()
    expect(normalizeRequestId('bad/id')).toBeUndefined()
    expect(normalizeRequestId(123)).toBeUndefined()
    expect(normalizeRequestId(null)).toBeUndefined()
  })

  it('records error request IDs with TTL expiry', () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-26T10:00:00Z'))

    expect(recordErrorRequestId('12345')).toBe('12345')
    expect(getRecentErrorRequestId()).toBe('12345')

    vi.advanceTimersByTime(59_000)
    expect(getRecentErrorRequestId()).toBe('12345')

    vi.advanceTimersByTime(2_000)
    expect(getRecentErrorRequestId()).toBeUndefined()
  })

  it('records x-request-id only from non-ok responses', () => {
    const okRes = new Response('{}', { status: 200, headers: { 'x-request-id': 'ok-99' } })
    expect(recordResponseRequestId(okRes)).toBeUndefined()
    expect(getRecentErrorRequestId()).toBeUndefined()

    const errRes = new Response('{}', { status: 500, headers: { 'x-request-id': 'err-500' } })
    expect(recordResponseRequestId(errRes)).toBe('err-500')
    expect(getRecentErrorRequestId()).toBe('err-500')

    const deniedRes = new Response('{}', { status: 403, headers: { 'x-request-id': 'err-403' } })
    expect(recordResponseRequestId(deniedRes)).toBe('err-403')
    expect(getRecentErrorRequestId()).toBe('err-403')
  })

  it('formats error messages with Ref suffix idempotently', () => {
    expect(formatErrorWithRequestId('Fehler beim Laden.', '42')).toBe('Fehler beim Laden. (Ref: #42)')
    expect(formatErrorWithRequestId('Fehler beim Laden. (Ref: #42)', '42')).toBe(
      'Fehler beim Laden. (Ref: #42)',
    )
    expect(formatErrorWithRequestId('Fehler beim Laden.', undefined)).toBe('Fehler beim Laden.')
    expect(formatErrorWithRequestId('Fehler beim Laden.', 'invalid id!')).toBe('Fehler beim Laden.')
  })

  it('extracts request IDs from error fields, headers, or recent cache', () => {
    expect(extractRequestId({ request_id: 'r-1' })).toBe('r-1')
    expect(extractRequestId({ requestId: 'r-2' })).toBe('r-2')
    expect(extractRequestId({ details: { request_id: 'r-3' } })).toBe('r-3')
    expect(extractRequestId({ context: { headers: new Headers({ 'x-request-id': 'r-4' }) } })).toBe('r-4')

    recordErrorRequestId('r-cached')
    expect(extractRequestId(new Error('boom'))).toBe('r-cached')
    expect(extractRequestId({ request_id: 'bad id' })).toBe('r-cached')
  })
})
