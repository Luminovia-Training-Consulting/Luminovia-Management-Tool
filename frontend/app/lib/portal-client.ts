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
    const timedFetch: typeof fetch = (input, init) => {
      const timeout = AbortSignal.timeout(timeoutMs)
      const signal = init?.signal ? AbortSignal.any([init.signal, timeout]) : timeout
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
