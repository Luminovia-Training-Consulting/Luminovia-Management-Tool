import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { z } from 'zod'
import {
  READ_RETRY_DELAYS_MS,
  classifyRpcError,
  errorMessage,
  httpStatus,
  isTransientReadError,
  refreshSessionOnAuthError,
  sleepWithSignal,
  withReadRetry,
} from '../app/lib/read-retry'
import { scopedReadRpc } from '../app/lib/scoped-rpc'
import { sessionReadRequest } from '../app/lib/order-request'
import {
  clearPortalQueries,
  invalidateDomainQueries,
  registerPortalCacheClearHook,
  registerPortalDomainInvalidationHook,
} from '../app/lib/query-client'

function makeSession(userId = 'u1', token = 'tok-1'): Session {
  return {
    access_token: token,
    refresh_token: 'ref-1',
    expires_in: 3600,
    token_type: 'bearer',
    user: { id: userId } as Session['user'],
  }
}

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  clearPortalQueries()
})

describe('read-retry', () => {
  it('defines [120, 350, 750]ms production delays and classifies transient vs non-retryable errors', () => {
    expect(READ_RETRY_DELAYS_MS).toEqual([120, 350, 750])

    for (const status of [429, 502, 503, 504, 520, 522, 523, 524]) {
      expect(isTransientReadError({ message: 'temp' }, status)).toBe(true)
      expect(isTransientReadError({ status })).toBe(true)
    }
    expect(isTransientReadError({ message: 'timeout' }, 408)).toBe(false)
    expect(isTransientReadError({ status: 408 })).toBe(false)
    expect(isTransientReadError({ message: 'gateway dropped' }, 0)).toBe(true)
    expect(isTransientReadError({ status: 0, message: 'network' })).toBe(true)
    expect(isTransientReadError(null, 0)).toBe(false)

    for (const code of [
      'finance_busy',
      'import_busy',
      'finance_unavailable',
      'portal_unavailable',
      'PT503',
      'PGRST000',
    ]) {
      expect(isTransientReadError({ code })).toBe(true)
    }

    expect(isTransientReadError(new DOMException('timed out', 'TimeoutError'))).toBe(false)
    expect(isTransientReadError(new TypeError('Failed to fetch'))).toBe(true)
    expect(isTransientReadError(new TypeError('Load failed'))).toBe(true)
    expect(isTransientReadError(new TypeError('Cannot read properties of undefined'))).toBe(false)

    expect(isTransientReadError(Object.assign(new Error('edge'), { name: 'FunctionsFetchError' }))).toBe(true)
    expect(isTransientReadError(Object.assign(new Error('relay'), { name: 'FunctionsRelayError' }))).toBe(
      true,
    )
    expect(
      isTransientReadError(
        Object.assign(new Error('http'), { name: 'FunctionsHttpError', context: { status: 503 } }),
      ),
    ).toBe(true)
    expect(
      isTransientReadError(
        Object.assign(new Error('http'), { name: 'FunctionsHttpError', context: { status: 400 } }),
      ),
    ).toBe(false)

    for (const status of [400, 401, 403, 404, 409, 410, 412, 422, 500]) {
      expect(isTransientReadError({ code: 'finance_busy' }, status)).toBe(false)
    }
    expect(isTransientReadError(new DOMException('cancelled', 'AbortError'))).toBe(false)
    expect(isTransientReadError(new Error('boom'))).toBe(false)

    const parsed = z.string().safeParse(42)
    expect(parsed.success).toBe(false)
    if (!parsed.success) {
      expect(isTransientReadError(parsed.error)).toBe(false)
      expect(classifyRpcError(parsed.error)).toBe('validation')
    }

    vi.stubGlobal('navigator', { onLine: false })
    expect(isTransientReadError({ code: 'PT503', status: 503 })).toBe(false)
    expect(classifyRpcError({ code: 'PT503', status: 503 })).toBe('offline')
  })

  it('exports httpStatus, errorMessage, and classifyRpcError helpers', () => {
    expect(httpStatus({ status: 504 })).toBe(504)
    expect(httpStatus({ status: 500 }, 502)).toBe(502)
    expect(httpStatus({ context: { status: 429 } })).toBe(429)
    expect(httpStatus({ status: 0 })).toBe(0)
    expect(httpStatus('nope')).toBeUndefined()

    expect(errorMessage(new Error('kaputt'))).toBe('kaputt')
    expect(errorMessage({ message: 'hinweis' })).toBe('hinweis')
    expect(errorMessage('text')).toBe('text')
    expect(errorMessage(null)).toBe('')

    expect(classifyRpcError(new DOMException('stop', 'AbortError'))).toBe('aborted')
    expect(classifyRpcError({ status: 401 })).toBe('auth')
    expect(classifyRpcError({ code: '42501' })).toBe('forbidden')
    expect(classifyRpcError({ status: 404 })).toBe('not_found')
    expect(classifyRpcError({ status: 409 })).toBe('conflict')
    expect(classifyRpcError({ status: 422 })).toBe('validation')
    expect(classifyRpcError({ status: 503 })).toBe('transient')
    expect(classifyRpcError(new Error('boom'))).toBe('fatal')
  })

  it('retries up to 3 times with jittered backoff delays and respects abort signals', async () => {
    vi.useFakeTimers()
    const observedDelays: number[] = []
    const fn = vi
      .fn<() => Promise<string>>()
      .mockRejectedValueOnce(Object.assign(new Error('temp1'), { status: 502 }))
      .mockRejectedValueOnce(Object.assign(new Error('temp2'), { status: 503 }))
      .mockRejectedValueOnce(Object.assign(new Error('temp3'), { status: 504 }))
      .mockResolvedValueOnce('ok')

    const pending = withReadRetry(fn, {
      delaysMs: READ_RETRY_DELAYS_MS,
      onRetry: (_error, _attempt, delayMs) => {
        observedDelays.push(delayMs)
      },
    })
    expect(fn).toHaveBeenCalledTimes(1)
    for (const base of READ_RETRY_DELAYS_MS) {
      await vi.advanceTimersByTimeAsync(Math.ceil(base * 1.25))
    }
    await expect(pending).resolves.toBe('ok')
    expect(fn).toHaveBeenCalledTimes(4)
    expect(observedDelays).toHaveLength(3)
    for (let i = 0; i < READ_RETRY_DELAYS_MS.length; i += 1) {
      const base = READ_RETRY_DELAYS_MS[i]!
      expect(observedDelays[i]).toBeGreaterThanOrEqual(base * 0.75)
      expect(observedDelays[i]).toBeLessThanOrEqual(base * 1.25)
    }

    const controller = new AbortController()
    const sleeper = sleepWithSignal(500, controller.signal)
    const rejection = expect(sleeper).rejects.toThrow('stop')
    controller.abort(new Error('stop'))
    await rejection
  })

  it('prevents compounding retries when inner withReadRetry has exhausted attempts', async () => {
    const innerError = Object.assign(new Error('still down'), { status: 503 })
    const inner = vi.fn(async () => {
      throw innerError
    })
    const outer = vi.fn(() => withReadRetry(inner, { delaysMs: [0, 0] }))

    await expect(withReadRetry(outer, { delaysMs: [0, 0, 0] })).rejects.toBe(innerError)
    expect(outer).toHaveBeenCalledTimes(1)
    expect(inner).toHaveBeenCalledTimes(3)
  })

  it('deduplicates concurrent 401 refreshSession calls per client for the same user', async () => {
    const original = makeSession('u1', 'tok-old')
    const refreshed = makeSession('u1', 'tok-new')
    const refreshSession = vi.fn(async () => {
      await Promise.resolve()
      return { data: { session: refreshed }, error: null }
    })
    const client = { auth: { refreshSession } } as unknown as SupabaseClient

    const [a, b] = await Promise.all([
      refreshSessionOnAuthError(client, original),
      refreshSessionOnAuthError(client, original),
    ])
    expect(a?.access_token).toBe('tok-new')
    expect(b?.access_token).toBe('tok-new')
    expect(refreshSession).toHaveBeenCalledTimes(1)

    const noRefreshClient = { auth: {} } as unknown as SupabaseClient
    await expect(refreshSessionOnAuthError(noRefreshClient, original)).resolves.toBeNull()
  })

  it('retries thrown network errors, 504/408/status:0, and single-flight 401 refresh in scopedReadRpc/sessionReadRequest', async () => {
    const original = makeSession('u1', 'tok-old')
    const refreshed = makeSession('u1', 'tok-new')
    const headers: string[] = []
    let attempt = 0
    const rpc = vi.fn(() => {
      const chain = {
        eq: () => chain,
        setHeader: (_k: string, v: string) => {
          headers.push(v)
          return chain
        },
        abortSignal: async () => {
          attempt++
          if (attempt === 1) throw new TypeError('Failed to fetch')
          if (attempt === 2) return { data: null, error: { message: 'timeout' }, status: 504 }
          if (attempt === 3) return { data: null, error: { message: 'drop' }, status: 0 }
          if (attempt === 4) return { data: null, error: { code: 'PGRST301' }, status: 401 }
          return { data: { ok: true }, error: null, status: 200 }
        },
      }
      return chain
    })
    let didRefresh = false
    const getSession = vi.fn(async () => ({
      data: { session: didRefresh ? refreshed : original },
      error: null,
    }))
    const refreshSession = vi.fn(async () => {
      didRefresh = true
      return { data: { session: refreshed }, error: null }
    })
    const client = { rpc, auth: { getSession, refreshSession } } as unknown as SupabaseClient

    const data = await scopedReadRpc(
      { client, session: original, signal: new AbortController().signal, permissions: [] },
      'finance_summary',
    )
    expect(data).toEqual({ ok: true })
    expect(refreshSession).toHaveBeenCalledTimes(1)
    expect(headers.at(-1)).toBe('Bearer tok-new')

    let readAttempt = 0
    const readRpc = vi.fn(() => {
      const chain = {
        eq: () => chain,
        setHeader: () => chain,
        abortSignal: async () => {
          readAttempt++
          if (readAttempt === 1) return { data: null, error: { message: 'busy' }, status: 503 }
          return { data: [1, 2], error: null, status: 200 }
        },
      }
      return chain
    })
    const readClient = {
      rpc: readRpc,
      auth: { getSession: vi.fn(async () => ({ data: { session: original }, error: null })) },
    } as unknown as SupabaseClient
    await expect(
      sessionReadRequest(
        readClient,
        original,
        'session_directory',
        { p_lookup: 'roles', user: original.user.id },
        new AbortController().signal,
      ),
    ).resolves.toEqual([1, 2])
    expect(readRpc).toHaveBeenCalledTimes(2)
  })

  it('invokes query-client clear and domain invalidation hooks', () => {
    const onClear = vi.fn()
    const onInvalidate = vi.fn()
    const offClear = registerPortalCacheClearHook(onClear)
    const offInvalidate = registerPortalDomainInvalidationHook(onInvalidate)

    invalidateDomainQueries('agenda')
    expect(onInvalidate).toHaveBeenCalledWith(['agenda'])

    clearPortalQueries()
    expect(onClear).toHaveBeenCalledTimes(1)

    offClear()
    offInvalidate()
    invalidateDomainQueries('agenda')
    clearPortalQueries()
    expect(onInvalidate).toHaveBeenCalledTimes(1)
    expect(onClear).toHaveBeenCalledTimes(1)
  })
})
