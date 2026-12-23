import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { NativeRpcName, NativeRpcRequestMap } from '../../shared/generated/rust'
import { assertCurrent } from './portal-setup'

export type { NativeRpcName, NativeRpcRequestMap }

// Normalize ts-rs empty-struct markers (Record<symbol, never>) so empty RPC calls accept {}
// or omitted args while rejecting unexpected properties on literal native RPC names.
type NormalizeEmpty<T> = T extends unknown
  ? T extends Record<symbol, never>
    ? keyof T extends symbol
      ? Record<string, never>
      : T
    : T
  : never

export type NativeRpcArgs<K extends NativeRpcName> = NormalizeEmpty<NativeRpcRequestMap[K]>

type AllowsEmptyArgs<T> = Record<string, never> extends T ? true : false

export type ScopedRpcArgTuple<R extends string> = [R] extends [NativeRpcName]
  ? AllowsEmptyArgs<NativeRpcArgs<R>> extends true
    ? [args?: NativeRpcArgs<R>]
    : [args: NativeRpcArgs<R>]
  : [args?: Record<string, unknown>]

export type RequestContext = {
  client: SupabaseClient
  session: Session
  signal: AbortSignal
  permissions: readonly string[]
}

export const BUSY_RETRY_DELAYS_MS = [180, 420] as const
/** Upper bound per RPC attempt so loading states can never hang on a stalled connection. */
export const RPC_TIMEOUT_MS = 30_000

const TRANSIENT_ERROR_CODES = new Set([
  'finance_busy',
  'import_busy',
  'finance_unavailable',
  'portal_unavailable',
])
const TRANSIENT_HTTP_STATUSES = new Set([429, 502, 503])

export function hasExplicitTransientCode(error: unknown): boolean {
  if (typeof error !== 'object' || error === null) return false
  const code = 'code' in error && typeof error.code === 'string' ? error.code : ''
  if (TRANSIENT_ERROR_CODES.has(code)) return true
  const message = 'message' in error && typeof error.message === 'string' ? error.message : ''
  return (
    message.includes('finance_busy') ||
    message.includes('import_busy') ||
    message.includes('finance_unavailable') ||
    message.includes('portal_unavailable')
  )
}

export function isBusyRpcError(error: unknown, status?: number): boolean {
  if (typeof error !== 'object' || error === null) return false
  const effectiveStatus = status ?? ('status' in error ? Number(error.status) : undefined)
  if (effectiveStatus !== undefined && !Number.isNaN(effectiveStatus)) {
    return TRANSIENT_HTTP_STATUSES.has(effectiveStatus)
  }
  return hasExplicitTransientCode(error)
}

export function shouldRetryBusyRpc(
  error: unknown,
  status: number | undefined,
  args: Record<string, unknown>,
): boolean {
  if (!isBusyRpcError(error, status)) return false
  const hasReplayGuard = 'p_request_id' in args || 'p_client_id' in args || 'p_idempotency_key' in args
  return !hasReplayGuard || hasExplicitTransientCode(error)
}

export function isAuthTokenError(error: unknown, status?: number): boolean {
  if (typeof error !== 'object' || error === null) return false
  const effectiveStatus = status ?? ('status' in error ? Number(error.status) : undefined)
  if (effectiveStatus === 401) return true
  const code = 'code' in error && typeof error.code === 'string' ? error.code : ''
  return code === 'PGRST301' || code === 'PT401'
}

/**
 * Confirm the session still belongs to the same user. If the access token rotated
 * transparently in the background for the same `user.id`, return the fresh session
 * instead of failing with `session_changed`.
 */
export async function resolveCurrentSession(
  client: SupabaseClient,
  expected: Session,
): Promise<{ session: Session; rotated: boolean }> {
  try {
    await assertCurrent(client, expected)
    return { session: expected, rotated: false }
  } catch (error) {
    if (!(error instanceof Error) || error.message !== 'session_changed') throw error
    const { data, error: sessionError } = await client.auth.getSession()
    const fresh = data.session
    if (sessionError || !fresh || fresh.user.id !== expected.user.id || !fresh.access_token) {
      throw new Error('session_changed', { cause: error })
    }
    return { session: fresh, rotated: fresh.access_token !== expected.access_token }
  }
}

export function sleepAbortable(ms: number, signal: AbortSignal): Promise<void> {
  if (signal.aborted) return Promise.reject(signal.reason ?? new DOMException('Aborted', 'AbortError'))
  return new Promise((resolve, reject) => {
    const onAbort = () => {
      clearTimeout(timer)
      reject(signal.reason ?? new DOMException('Aborted', 'AbortError'))
    }
    const timer = setTimeout(() => {
      signal.removeEventListener('abort', onAbort)
      resolve()
    }, ms)
    signal.addEventListener('abort', onAbort, { once: true })
  })
}

export function scopedRpc<R extends string>(
  ctx: RequestContext,
  route: R,
  ...rest: ScopedRpcArgTuple<R>
): Promise<unknown>
export async function scopedRpc(
  ctx: RequestContext,
  route: string,
  args: Record<string, unknown> = {},
): Promise<unknown> {
  const { client, session, signal } = ctx
  let activeSession = (await resolveCurrentSession(client, session)).session
  signal.throwIfAborted()
  let tokenRetried = false
  let busyAttempt = 0
  for (;;) {
    const { data, error, status } = await client
      .rpc(route, args)
      .setHeader('Authorization', 'Bearer ' + activeSession.access_token)
      .abortSignal(AbortSignal.any([signal, AbortSignal.timeout(RPC_TIMEOUT_MS)]))
    signal.throwIfAborted()
    if (!error) {
      await resolveCurrentSession(client, activeSession)
      signal.throwIfAborted()
      return data
    }
    if (!tokenRetried && isAuthTokenError(error, status)) {
      const resolved = await resolveCurrentSession(client, activeSession)
      signal.throwIfAborted()
      if (resolved.rotated) {
        activeSession = resolved.session
        tokenRetried = true
        continue
      }
    }
    const delay = BUSY_RETRY_DELAYS_MS[busyAttempt++]
    if (delay === undefined || !shouldRetryBusyRpc(error, status, args)) throw error
    await sleepAbortable(delay, signal)
    activeSession = (await resolveCurrentSession(client, activeSession)).session
    signal.throwIfAborted()
  }
}

export type ScopedRpc = <R extends string>(method: R, ...args: ScopedRpcArgTuple<R>) => Promise<unknown>

export function accessDenied(reason: unknown) {
  if (reason instanceof Error && ['denied', 'session_changed'].includes(reason.message)) return true
  return (
    typeof reason === 'object' &&
    reason !== null &&
    (('code' in reason && ['42501', 'PT401', 'PT403', 'PGRST301'].includes(String(reason.code))) ||
      ('status' in reason && (reason.status === 401 || reason.status === 403)))
  )
}
