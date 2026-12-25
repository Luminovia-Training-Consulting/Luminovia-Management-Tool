import { createClient, type SupabaseClient } from '@supabase/supabase-js'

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
    const currentSessionPath = `${endpointBasePath}/functions/v1/accounts/v1/sessions/current`
    const timedFetch: typeof fetch = async (input, init) => {
      const timeout = AbortSignal.timeout(timeoutMs)
      const callerSignal = init?.signal ?? (input instanceof Request ? input.signal : undefined)
      const signal = callerSignal ? AbortSignal.any([callerSignal, timeout]) : timeout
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
            return fetch(input, { ...init, signal })
          }
          return response
        }
      }
      return fetch(input, { ...init, signal })
    }
    return createClient(endpoint.href, key, {
      global: { fetch: timedFetch },
      auth: { flowType: 'pkce', persistSession: true, autoRefreshToken: true, detectSessionInUrl: false },
    })
  } catch {
    return null
  }
}
