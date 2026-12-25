import { afterEach, describe, expect, it, vi } from 'vitest'
import { portalClient } from '../app/lib/portal-client'

afterEach(() => vi.unstubAllGlobals())

function extractFetch(backendUrl: string): typeof fetch {
  const client = portalClient(backendUrl, 'sb_publishable_test')
  expect(client).not.toBeNull()
  const fetchFn = (client as unknown as { fetch: typeof fetch }).fetch
  expect(typeof fetchFn).toBe('function')
  return fetchFn
}

describe('portalClient timedFetch logout rewrite', () => {
  it('rewrites POST /auth/v1/logout?scope=local to DELETE /functions/v1/accounts/v1/sessions/current?scope=local without body', async () => {
    const mockFetch = vi.fn<typeof fetch>(async () => new Response(null, { status: 204 }))
    vi.stubGlobal('fetch', mockFetch)

    const client = portalClient('https://example.invalid/backend', 'sb_publishable_test')
    expect(client).not.toBeNull()
    const timedFetch = (client as unknown as { auth: { fetch: typeof fetch } }).auth.fetch
    const response = await timedFetch('https://example.invalid/backend/auth/v1/logout?scope=local', {
      method: 'POST',
      headers: {
        Authorization: 'Bearer jwt-token',
        'Content-Type': 'application/json',
      },
      body: '{}',
    })

    expect(response.status).toBe(204)
    expect(mockFetch).toHaveBeenCalledTimes(1)
    const [url, init] = mockFetch.mock.calls[0]!
    expect(url).toBe('https://example.invalid/backend/functions/v1/accounts/v1/sessions/current?scope=local')
    expect(init?.method).toBe('DELETE')
    expect(init?.body).toBeUndefined()
    const headers = new Headers(init?.headers)
    expect(headers.get('authorization')).toBe('Bearer jwt-token')
    expect(headers.get('content-type')).toBeNull()
  })

  it('rewrites POST /auth/v1/logout?scope=others on root endpoint', async () => {
    const mockFetch = vi.fn<typeof fetch>(async () => new Response(null, { status: 204 }))
    vi.stubGlobal('fetch', mockFetch)

    const client = portalClient('https://example.invalid', 'sb_publishable_test')
    expect(client).not.toBeNull()
    const timedFetch = (client as unknown as { auth: { fetch: typeof fetch } }).auth.fetch
    const response = await timedFetch('https://example.invalid/auth/v1/logout?scope=others', {
      method: 'POST',
      headers: { Authorization: 'Bearer jwt-token' },
    })

    expect(response.status).toBe(204)
    expect(mockFetch).toHaveBeenCalledTimes(1)
    const [url, init] = mockFetch.mock.calls[0]!
    expect(url).toBe('https://example.invalid/functions/v1/accounts/v1/sessions/current?scope=others')
    expect(init?.method).toBe('DELETE')
  })

  it('falls back to original POST /auth/v1/logout when DELETE returns 404', async () => {
    const mockFetch = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(null, { status: 404 }))
      .mockResolvedValueOnce(new Response(null, { status: 204 }))
    vi.stubGlobal('fetch', mockFetch)

    const timedFetch = extractFetch('https://example.invalid/backend')
    const response = await timedFetch('https://example.invalid/backend/auth/v1/logout?scope=global', {
      method: 'POST',
      headers: { Authorization: 'Bearer jwt-token', 'Content-Type': 'application/json' },
      body: '{}',
    })

    expect(response.status).toBe(204)
    expect(mockFetch).toHaveBeenCalledTimes(2)
    expect(mockFetch.mock.calls[0]![0]).toBe(
      'https://example.invalid/backend/functions/v1/accounts/v1/sessions/current?scope=global',
    )
    expect(mockFetch.mock.calls[0]![1]?.method).toBe('DELETE')
    expect(mockFetch.mock.calls[1]![0]).toBe('https://example.invalid/backend/auth/v1/logout?scope=global')
    expect(mockFetch.mock.calls[1]![1]?.method).toBe('POST')
    expect(mockFetch.mock.calls[1]![1]?.body).toBe('{}')
  })

  it('does not rewrite cross-origin logout or non-logout paths', async () => {
    const mockFetch = vi.fn<typeof fetch>(async () => new Response(null, { status: 204 }))
    vi.stubGlobal('fetch', mockFetch)

    const timedFetch = extractFetch('https://example.invalid/backend')
    await timedFetch('https://other.invalid/backend/auth/v1/logout?scope=local', {
      method: 'POST',
      headers: { Authorization: 'Bearer jwt-token' },
    })
    await timedFetch('https://example.invalid/backend/auth/v1/logout/extra', {
      method: 'POST',
      headers: { Authorization: 'Bearer jwt-token' },
    })

    expect(mockFetch).toHaveBeenCalledTimes(2)
    expect(mockFetch.mock.calls[0]![0]).toBe('https://other.invalid/backend/auth/v1/logout?scope=local')
    expect(mockFetch.mock.calls[0]![1]?.method).toBe('POST')
    expect(mockFetch.mock.calls[1]![0]).toBe('https://example.invalid/backend/auth/v1/logout/extra')
    expect(mockFetch.mock.calls[1]![1]?.method).toBe('POST')
  })
})
