import type { SupabaseClient, Session } from '@supabase/supabase-js'
import type { InstallationCapabilities, PortalAccessInput } from '../../shared/generated/rust'
import { abortSignalTimeout } from './abort-signal'

export type { InstallationCapabilities, PortalAccessInput }
export type PortalLink = { type: 'invite' | 'recovery' | 'pkce'; token: string } | { type: 'invalid' }

export function readPortalLink(location: URL): PortalLink | null {
  if (location.pathname.replace(/\/$/, '') !== '/auth/callback') return null
  const params = location.searchParams
  const type = params.get('type')
  const hash = params.get('token_hash')
  const code = params.get('code')
  if (location.hash) return { type: 'invalid' }
  if (
    params.size === 2 &&
    (type === 'invite' || type === 'recovery') &&
    hash &&
    /^[A-Za-z0-9_-]{20,512}$/.test(hash)
  )
    return { type, token: hash }
  if (params.size === 1 && code && /^[A-Za-z0-9_-]{20,512}$/.test(code)) return { type: 'pkce', token: code }
  return { type: 'invalid' }
}

export function validPassword(value: string) {
  return (
    value.length >= 8 &&
    value.length <= 128 &&
    /[A-Z]/.test(value) &&
    /[a-z]/.test(value) &&
    /[0-9]/.test(value) &&
    /[!@#$%^&*()_+\-=[\]{}|;:,.<>?/]/.test(value)
  )
}

type SessionResult = Awaited<ReturnType<SupabaseClient['auth']['getSession']>>
const inflightSessions = new WeakMap<SupabaseClient, Promise<SessionResult>>()

export async function assertCurrent(client: SupabaseClient, expected: Session) {
  let pending = inflightSessions.get(client)
  if (!pending) {
    pending = client.auth.getSession().finally(() => {
      if (inflightSessions.get(client) === pending) inflightSessions.delete(client)
    })
    inflightSessions.set(client, pending)
  }
  const { data, error } = await pending
  if (
    error ||
    data.session?.user.id !== expected.user.id ||
    data.session.access_token !== expected.access_token
  )
    throw new Error('session_changed')
}

/** Pin the initiating token. Do not write an SDK session captured before a possible logout. */
export async function savePortalPassword(
  client: SupabaseClient,
  expected: Session,
  backend: string,
  key: string,
  password: string,
) {
  if (!validPassword(password)) throw new Error('invalid_password')
  await updateAccount(client, expected, backend, key, { password })
}

export async function savePortalEmail(
  client: SupabaseClient,
  expected: Session,
  backend: string,
  key: string,
  value: string,
) {
  const { z } = await import('zod')
  const email = z.email().max(254).parse(value.trim())
  if (email.toLowerCase() === expected.user.email?.toLowerCase()) throw new Error('invalid_email')
  const user = await updateAccount(client, expected, backend, key, { email })
  if (user.email?.toLowerCase() === email.toLowerCase()) return 'saved'
  if (user.new_email && user.new_email.toLowerCase() !== email.toLowerCase())
    throw new Error('email_not_confirmed')
  return 'pending'
}

async function updateAccount(
  client: SupabaseClient,
  expected: Session,
  backend: string,
  key: string,
  change: { password: string } | { email: string },
) {
  await assertCurrent(client, expected)
  const response = await fetch(backend.replace(/\/+$/, '') + '/auth/v1/user', {
    method: 'PUT',
    headers: {
      apikey: key,
      Authorization: 'Bearer ' + expected.access_token,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(change),
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: abortSignalTimeout(15_000),
  })
  if (!response.ok) throw new Error('password' in change ? 'password_not_confirmed' : 'email_not_confirmed')
  const { z } = await import('zod')
  const saved = z
    .object({ id: z.literal(expected.user.id), email: z.string().nullish(), new_email: z.string().nullish() })
    .parse(await response.json())
  await assertCurrent(client, expected)
  return saved
}

export async function enrollAuthenticator(
  client: SupabaseClient,
  expected: Session,
  options?: { allowAdditional?: boolean },
) {
  const mfa = client.auth.mfa
  const { data, error } = await mfa.listFactors()
  if (error || (!options?.allowAdditional && data.totp.some((f) => f.status === 'verified'))) {
    throw new Error('factor_changed')
  }
  const allFactors = data.all ?? data.totp
  const usedNames = new Set(
    allFactors
      .filter(
        (factor) => factor.factor_type === 'totp' && factor.status === 'verified' && factor.friendly_name,
      )
      .map((factor) => factor.friendly_name),
  )
  let friendlyName = 'Portal authenticator'
  if (options?.allowAdditional && usedNames.has(friendlyName)) {
    let index = 2
    while (usedNames.has(`Portal authenticator ${index}`)) index++
    friendlyName = `Portal authenticator ${index}`
  }
  for (const factor of data.all ?? []) {
    if (
      factor.factor_type === 'totp' &&
      factor.status === 'unverified' &&
      factor.friendly_name === friendlyName
    ) {
      await assertCurrent(client, expected)
      const removed = await mfa.unenroll({ factorId: factor.id })
      if (removed.error) throw removed.error
    }
  }
  await assertCurrent(client, expected)
  const result = await mfa.enroll({ factorType: 'totp', issuer: 'Luminovia', friendlyName })
  if (result.error) throw result.error
  await assertCurrent(client, expected)
  return { id: result.data.id, secret: result.data.totp.secret, qr: result.data.totp.qr_code }
}
