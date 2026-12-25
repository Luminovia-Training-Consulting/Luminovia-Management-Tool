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
  it('recognizes transient codes and HTTP 429/502/503 errors', () => {
    expect(isBusyRpcError({ code: 'finance_busy' }, 503)).toBe(true)
    expect(isBusyRpcError({ code: 'import_busy' }, 503)).toBe(true)
    expect(isBusyRpcError({ code: 'finance_unavailable' }, 503)).toBe(true)
    expect(isBusyRpcError({ code: 'portal_unavailable' }, 503)).toBe(true)
    expect(isBusyRpcError({ message: 'Dienst (finance_busy)', status: 503 })).toBe(true)
    expect(isBusyRpcError({ code: 'finance_unavailable' })).toBe(true)
    expect(isBusyRpcError({ code: 'portal_unavailable' })).toBe(true)
    expect(isBusyRpcError({ message: 'Too Many Requests' }, 429)).toBe(true)
    expect(isBusyRpcError({ message: 'Bad Gateway' }, 502)).toBe(true)
    expect(isBusyRpcError({ message: 'Service Unavailable' }, 503)).toBe(true)
    expect(isBusyRpcError({ code: 'finance_busy' }, 500)).toBe(false)
    expect(isBusyRpcError({ code: '42501' }, 403)).toBe(false)
    expect(isBusyRpcError(null, 503)).toBe(false)
  })

  it('retries scopedRpc up to two times on 503 finance_busy and succeeds with 180ms/420ms backoff', async () => {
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
    await vi.advanceTimersByTimeAsync(179)
    expect(rpc).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(rpc).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(419)
    expect(rpc).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(1)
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

  it('retries sessionRequest on transient 503/429/502 errors and throws request_failed on non-transient errors', async () => {
    vi.useFakeTimers()
    const session = makeSession()
    const { client, rpc } = makeClient(
      [
        { data: null, error: { code: 'finance_unavailable' }, status: 503 },
        { data: null, error: { message: 'rate limited' }, status: 429 },
        { data: [{ id: '1' }], error: null, status: 200 },
      ],
      session,
    )
    const pending = sessionRequest(
      client,
      session,
      'session_directory',
      { p_lookup: 'roles', user: session.user.id },
      new AbortController().signal,
    )
    await vi.runAllTimersAsync()
    await expect(pending).resolves.toEqual([{ id: '1' }])
    expect(rpc).toHaveBeenCalledTimes(3)

    const { client: failClient, rpc: failRpc } = makeClient(
      [{ data: null, error: { code: '42501' }, status: 403 }],
      session,
    )
    await expect(
      sessionRequest(
        failClient,
        session,
        'session_directory',
        { p_lookup: 'roles', user: session.user.id },
        new AbortController().signal,
      ),
    ).rejects.toMatchObject({ message: 'request_failed', code: '42501', status: 403 })
    expect(failRpc).toHaveBeenCalledTimes(1)
  })

  it('refreshes and retries once when access_token rotates for the same user, but rejects different users', async () => {
    const original = makeSession()
    const rotated: Session = { ...original, access_token: 'tok-fresh' }
    const seenHeaders: string[] = []
    let calls = 0
    const rpc = vi.fn(() => {
      const chain = {
        eq: () => chain,
        setHeader: (_k: string, value: string) => {
          seenHeaders.push(value)
          return chain
        },
        abortSignal: async () => {
          calls++
          if (calls === 1) return { data: null, error: { code: 'PGRST301' }, status: 401 }
          return { data: { ok: true }, error: null, status: 200 }
        },
      }
      return chain
    })
    const getSession = vi
      .fn()
      .mockResolvedValueOnce({ data: { session: original }, error: null })
      .mockResolvedValue({ data: { session: rotated }, error: null })
    const client = { rpc, auth: { getSession } } as unknown as SupabaseClient

    await expect(
      sessionRequest(
        client,
        original,
        'session_directory',
        { p_lookup: 'roles', user: original.user.id },
        new AbortController().signal,
      ),
    ).resolves.toEqual({ ok: true })
    expect(seenHeaders).toEqual(['Bearer tok-test', 'Bearer tok-fresh'])
    expect(rpc).toHaveBeenCalledTimes(2)

    const otherUser: Session = {
      ...original,
      access_token: 'tok-other',
      user: { id: '00000000-0000-4000-8000-000000000002' } as Session['user'],
    }
    const switchedClient = {
      rpc: vi.fn(),
      auth: { getSession: vi.fn(async () => ({ data: { session: otherUser }, error: null })) },
    } as unknown as SupabaseClient
    await expect(
      scopedRpc(
        { client: switchedClient, session: original, signal: new AbortController().signal, permissions: [] },
        'finance_summary',
      ),
    ).rejects.toThrow('session_changed')
  })

  it('does not auto-retry replay-guarded mutations on generic 503 errors', async () => {
    const session = makeSession()
    const { client, rpc } = makeClient(
      [{ data: null, error: { code: 'PT503', message: 'uncertain' }, status: 503 }],
      session,
    )
    await expect(
      scopedRpc(
        { client, session, signal: new AbortController().signal, permissions: [] },
        'manage_enquiry',
        {
          p_enquiry_id: '00000000-0000-4000-8000-000000000010',
          p_action: 'note',
          p_payload: { note: 'test' },
          p_expected_version: 1,
          p_request_id: '00000000-0000-4000-8000-000000000099',
        },
      ),
    ).rejects.toMatchObject({ code: 'PT503' })
    expect(rpc).toHaveBeenCalledTimes(1)

    const { client: busyClient, rpc: busyRpc } = makeClient(
      [
        { data: null, error: { code: 'finance_busy' }, status: 503 },
        { data: { ok: true }, error: null, status: 200 },
      ],
      session,
    )
    vi.useFakeTimers()
    const pending = scopedRpc(
      { client: busyClient, session, signal: new AbortController().signal, permissions: [] },
      'manage_enquiry',
      {
        p_enquiry_id: '00000000-0000-4000-8000-000000000010',
        p_action: 'note',
        p_payload: { note: 'test' },
        p_expected_version: 1,
        p_request_id: '00000000-0000-4000-8000-000000000099',
      },
    )
    await vi.advanceTimersByTimeAsync(180)
    await expect(pending).resolves.toEqual({ ok: true })
    expect(busyRpc).toHaveBeenCalledTimes(2)
  })
})
