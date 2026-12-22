import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { sessionRequest } from '../app/lib/order-request'
import { isBusyRpcError, scopedRpc } from '../app/lib/scoped-rpc'

type RpcResult = {
  data: unknown
  error: { code?: string; message?: string; status?: number } | null
  status: number
}

function makeSession(): Session {
  return {
    access_token: 'tok-test',
    refresh_token: 'ref-test',
    expires_in: 3600,
    token_type: 'bearer',
    user: { id: '00000000-0000-4000-8000-000000000001' } as Session['user'],
  }
}

function makeClient(responses: RpcResult[], session: Session) {
  let index = 0
  const rpc = vi.fn(() => {
    const response = responses[index++] ?? responses.at(-1)!
    const chain = {
      eq: () => chain,
      setHeader: () => chain,
      abortSignal: async () => response,
    }
    return chain
  })
  const getSession = vi.fn(async () => ({ data: { session }, error: null }))
  const client = { rpc, auth: { getSession } } as unknown as SupabaseClient
  return { client, rpc }
}

afterEach(() => {
  vi.useRealTimers()
})

describe('finance_busy retry helpers', () => {
  it('recognizes only HTTP 503 finance_busy and import_busy errors', () => {
    expect(isBusyRpcError({ code: 'finance_busy' }, 503)).toBe(true)
    expect(isBusyRpcError({ code: 'import_busy' }, 503)).toBe(true)
    expect(isBusyRpcError({ message: 'Dienst (finance_busy)', status: 503 })).toBe(true)
    expect(isBusyRpcError({ code: 'finance_unavailable' }, 503)).toBe(false)
    expect(isBusyRpcError({ code: 'finance_busy' }, 500)).toBe(false)
    expect(isBusyRpcError({ code: '42501' }, 403)).toBe(false)
    expect(isBusyRpcError(null, 503)).toBe(false)
  })

  it('retries scopedRpc up to two times on 503 finance_busy and succeeds', async () => {
    vi.useFakeTimers()
    const session = makeSession()
    const { client, rpc } = makeClient(
      [
        { data: null, error: { code: 'finance_busy' }, status: 503 },
        { data: null, error: { code: 'import_busy' }, status: 503 },
        { data: { ok: true }, error: null, status: 200 },
      ],
      session,
    )
    const pending = scopedRpc(
      { client, session, signal: new AbortController().signal, permissions: [] },
      'finance_summary',
    )
    await vi.runAllTimersAsync()
    await expect(pending).resolves.toEqual({ ok: true })
    expect(rpc).toHaveBeenCalledTimes(3)
  })

  it('does not retry scopedRpc on non-busy errors', async () => {
    const session = makeSession()
    const { client, rpc } = makeClient(
      [{ data: null, error: { code: '42501', message: 'denied' }, status: 403 }],
      session,
    )
    await expect(
      scopedRpc(
        { client, session, signal: new AbortController().signal, permissions: [] },
        'finance_summary',
      ),
    ).rejects.toMatchObject({ code: '42501' })
    expect(rpc).toHaveBeenCalledTimes(1)
  })

  it('stops retrying scopedRpc after 3 total attempts and throws the busy error', async () => {
    vi.useFakeTimers()
    const session = makeSession()
    const { client, rpc } = makeClient(
      [{ data: null, error: { code: 'finance_busy' }, status: 503 }],
      session,
    )
    const assertion = expect(
      scopedRpc(
        { client, session, signal: new AbortController().signal, permissions: [] },
        'finance_summary',
      ),
    ).rejects.toMatchObject({ code: 'finance_busy' })
    await vi.runAllTimersAsync()
    await assertion
    expect(rpc).toHaveBeenCalledTimes(3)
  })

  it('aborts scopedRpc immediately when signal aborts during backoff', async () => {
    vi.useFakeTimers()
    const session = makeSession()
    const controller = new AbortController()
    const { client, rpc } = makeClient(
      [{ data: null, error: { code: 'finance_busy' }, status: 503 }],
      session,
    )
    const assertion = expect(
      scopedRpc({ client, session, signal: controller.signal, permissions: [] }, 'finance_summary'),
    ).rejects.toBeDefined()
    await vi.advanceTimersByTimeAsync(50)
    controller.abort(new DOMException('Cancelled', 'AbortError'))
    await assertion
    expect(rpc).toHaveBeenCalledTimes(1)
  })

  it('retries sessionRequest on 503 finance_busy and throws request_failed on non-busy 503', async () => {
    vi.useFakeTimers()
    const session = makeSession()
    const { client, rpc } = makeClient(
      [
        { data: null, error: { code: 'finance_busy' }, status: 503 },
        { data: [{ id: '1' }], error: null, status: 200 },
      ],
      session,
    )
    const pending = sessionRequest(client, session, 'session_directory', {}, new AbortController().signal)
    await vi.runAllTimersAsync()
    await expect(pending).resolves.toEqual([{ id: '1' }])
    expect(rpc).toHaveBeenCalledTimes(2)

    const { client: failClient, rpc: failRpc } = makeClient(
      [{ data: null, error: { code: 'finance_unavailable' }, status: 503 }],
      session,
    )
    await expect(
      sessionRequest(failClient, session, 'session_directory', {}, new AbortController().signal),
    ).rejects.toMatchObject({ message: 'request_failed', code: 'finance_unavailable', status: 503 })
    expect(failRpc).toHaveBeenCalledTimes(1)
  })
})
