import { createClient, type SupabaseClient } from '@supabase/supabase-js'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
import { recordResponseRequestId } from './request-correlation'

/** Same public configuration contract as the existing browser client. */
export function portalClient(url: unknown, key: unknown): SupabaseClient | null {
  if (typeof url !== 'string' || typeof key !== 'string') return null
  try {
    const endpoint = new URL(url)
    const local = ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname)
    if (
      endpoint.username ||
      endpoint.password ||
      endpoint.search ||
      endpoint.hash ||
      (endpoint.protocol !== 'https:' && !(local && endpoint.protocol === 'http:'))
    )
      return null
    if (!/^sb_publishable_[a-zA-Z0-9_-]+$/.test(key)) {
      const parts = key.split('.')
      if (parts.length !== 3 || !parts[1]) return null
      const claims = JSON.parse(atob(parts[1].replace(/-/g, '+').replace(/_/g, '/')))
      if (claims?.role !== 'anon') return null
    }
    const timeoutMs = 45_000
    const endpointBasePath = endpoint.pathname.replace(/\/+$/, '')
    const logoutPath = `${endpointBasePath}/auth/v1/logout`
    const refreshTokenPath = `${endpointBasePath}/auth/v1/token`
    const currentSessionPath = `${endpointBasePath}/functions/v1/accounts/v1/sessions/current`
    const refreshLockName = `luminovia-auth-refresh:${endpoint.origin}${endpointBasePath}`
    let pendingRefresh: Promise<void> = Promise.resolve()

    const withSingleTabRefreshLock = async <T>(signal: AbortSignal, fn: () => Promise<T>): Promise<T> => {
      const waitForPrevious = pendingRefresh
      let release!: () => void
      pendingRefresh = new Promise<void>((resolve) => {
        release = resolve
      })
      await waitForPrevious
      try {
        signal.throwIfAborted()
        return await fn()
      } finally {
        release()
      }
    }

    const withRefreshLock = async <T>(signal: AbortSignal, fn: () => Promise<T>): Promise<T> => {
      const locks = typeof navigator !== 'undefined' ? navigator.locks : undefined
      if (locks && typeof locks.request === 'function') {
        let started = false
        try {
          return await locks.request(refreshLockName, { mode: 'exclusive', signal }, async () => {
            started = true
            return await fn()
          })
        } catch (error) {
          const name =
            typeof error === 'object' && error !== null && 'name' in error
              ? String((error as { name?: unknown }).name)
              : ''
          if (!started && !signal.aborted && (name === 'SecurityError' || name === 'NotSupportedError')) {
            return await withSingleTabRefreshLock(signal, fn)
          }
          throw error
        }
      }
      return await withSingleTabRefreshLock(signal, fn)
    }

    const timedFetch: typeof fetch = async (input, init) => {
      const timeout = abortSignalTimeout(timeoutMs)
      const callerSignal = init?.signal ?? (input instanceof Request ? input.signal : undefined)
      const signal = callerSignal ? abortSignalAny([callerSignal, timeout]) : timeout
      const method = (init?.method ?? (input instanceof Request ? input.method : 'GET')).toUpperCase()
      if (method === 'POST') {
        let parsed: URL | null = null
        try {
          parsed = new URL(input instanceof Request ? input.url : String(input))
        } catch {
          parsed = null
        }
        if (parsed && parsed.origin === endpoint.origin && parsed.pathname === logoutPath) {
          const target = new URL(currentSessionPath, endpoint.origin)
          target.search = parsed.search
          const headers = new Headers(input instanceof Request ? input.headers : undefined)
          if (init?.headers) {
            new Headers(init.headers).forEach((value, name) => headers.set(name, value))
          }
          headers.delete('content-type')
          headers.delete('content-length')
          const credentials = init?.credentials ?? (input instanceof Request ? input.credentials : undefined)
          const response = await fetch(target.href, {
            method: 'DELETE',
            headers,
            signal,
            ...(credentials !== undefined ? { credentials } : {}),
          })
          if (response.status === 404) {
            const fallback = await fetch(input, { ...init, signal })
            recordResponseRequestId(fallback)
            return fallback
          }
          recordResponseRequestId(response)
          return response
        }
        if (
          parsed &&
          parsed.origin === endpoint.origin &&
          parsed.pathname === refreshTokenPath &&
          parsed.searchParams.get('grant_type') === 'refresh_token'
        ) {
          return withRefreshLock(signal, async () => {
            const response = await fetch(input, { ...init, signal })
            recordResponseRequestId(response)
            return response
          })
        }
      }
      const response = await fetch(input, { ...init, signal })
      recordResponseRequestId(response)
      return response
    }
    return createClient(endpoint.href, key, {
      global: { fetch: timedFetch },
      auth: { flowType: 'pkce', persistSession: true, autoRefreshToken: true, detectSessionInUrl: false },
    })
  } catch {
    return null
  }
}
