import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { NativeRpcName, NativeRpcRequestMap, NativeRpcResponseMap } from '../../shared/generated/rust'
import { assertCurrent } from './portal-setup'
import {
  classifyRpcError,
  defaultReadRetryDelays,
  errorMessage,
  httpStatus,
  isReadErrorExhausted,
  isTransientReadError,
  markReadErrorExhausted,
  refreshSessionOnAuthError,
  sleepWithSignal,
  type RpcErrorKind,
} from './read-retry'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'

export type { NativeRpcName, NativeRpcRequestMap, NativeRpcResponseMap, RpcErrorKind }
export { classifyRpcError, errorMessage, httpStatus }

export type RpcRetryMode = 'busy-only' | 'read'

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

export type NativeRpcResult<R extends string> = [R] extends [NativeRpcName]
  ? NativeRpcResponseMap[R]
  : unknown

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
  retry?: RpcRetryMode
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
  const effectiveStatus = httpStatus(error, status)
  if (effectiveStatus !== undefined) {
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
  const effectiveStatus = httpStatus(error, status)
  if (effectiveStatus === 401) return true
  const code = 'code' in error && typeof error.code === 'string' ? error.code : ''
  return code === 'PGRST301' || code === 'PT401'
}

let activeInMemorySession: Session | null = null

/**
 * Sync the live in-memory Supabase session from `portal.client.ts` so RPC calls
 * avoid calling `client.auth.getSession()` on every request.
 */
export function setActivePortalSession(session: Session | null): void {
  activeInMemorySession = session
}

export function getActivePortalSession(): Session | null {
  return activeInMemorySession
}

/**
 * Confirm the session still belongs to the same user. Uses the reactive in-memory
 * session when synced, falling back to `client.auth.getSession()` for standalone callers.
 */
export async function resolveCurrentSession(
  client: SupabaseClient,
  expected: Session,
): Promise<{ session: Session; rotated: boolean }> {
  if (activeInMemorySession !== null) {
    if (activeInMemorySession.user.id !== expected.user.id || !activeInMemorySession.access_token) {
      throw new Error('session_changed')
    }
    return {
      session: activeInMemorySession,
      rotated: activeInMemorySession.access_token !== expected.access_token,
    }
  }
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
  return sleepWithSignal(ms, signal)
}

export interface ExecuteScopedRpcOptions {
  rowId?: string
  retry?: RpcRetryMode
  wrapError?: (error: unknown, status: number | undefined) => unknown
}

export async function executeScopedRpc(
  ctx: RequestContext,
  route: string,
  args: Record<string, unknown> = {},
  options: ExecuteScopedRpcOptions = {},
): Promise<unknown> {
  const { client, session, signal } = ctx
  const retryMode = options.retry ?? ctx.retry ?? 'busy-only'
  const delays = retryMode === 'read' ? defaultReadRetryDelays() : BUSY_RETRY_DELAYS_MS
  signal.throwIfAborted()
  let activeSession = (await resolveCurrentSession(client, session)).session
  signal.throwIfAborted()
  let tokenRetried = false
  let retryAttempt = 0
  for (;;) {
    const query = client.rpc(route, args)
    const builder = (options.rowId ? query.eq('id', options.rowId) : query)
      .setHeader('Authorization', 'Bearer ' + activeSession.access_token)
      .abortSignal(abortSignalAny([signal, abortSignalTimeout(RPC_TIMEOUT_MS)]))
    let data: unknown
    let error: unknown
    let status: number | undefined
    if (retryMode === 'read') {
      try {
        ;({ data, error, status } = await builder)
      } catch (thrown) {
        signal.throwIfAborted()
        if (isReadErrorExhausted(thrown) || !isTransientReadError(thrown)) {
          throw thrown
        }
        const delay = delays[retryAttempt++]
        if (delay === undefined) {
          markReadErrorExhausted(thrown)
          throw thrown
        }
        await sleepWithSignal(delay, signal)
        activeSession = (await resolveCurrentSession(client, activeSession)).session
        signal.throwIfAborted()
        continue
      }
    } else {
      ;({ data, error, status } = await builder)
    }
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
      const refreshed = await refreshSessionOnAuthError(client, activeSession)
      signal.throwIfAborted()
      if (refreshed) {
        if (activeInMemorySession?.user.id === refreshed.user.id) {
          activeInMemorySession = refreshed
        }
        activeSession = refreshed
        tokenRetried = true
        continue
      }
    }
    const retryable =
      retryMode === 'read'
        ? !isReadErrorExhausted(error) && isTransientReadError(error, status)
        : shouldRetryBusyRpc(error, status, args)
    const delay = delays[retryAttempt++]
    if (delay === undefined || !retryable) {
      const finalError = options.wrapError ? options.wrapError(error, status) : error
      if (retryMode === 'read' && delay === undefined && retryable) {
        markReadErrorExhausted(error)
        markReadErrorExhausted(finalError)
      }
      throw finalError
    }
    await sleepWithSignal(delay, signal)
    activeSession = (await resolveCurrentSession(client, activeSession)).session
    signal.throwIfAborted()
  }
}

export function scopedRpc<R extends string, T = NativeRpcResult<R>>(
  ctx: RequestContext,
  route: R,
  ...rest: ScopedRpcArgTuple<R>
): Promise<T>
export function scopedRpc(
  ctx: RequestContext,
  route: string,
  args: Record<string, unknown> = {},
): Promise<unknown> {
  return executeScopedRpc(ctx, route, args)
}

export function scopedReadRpc<R extends string, T = NativeRpcResult<R>>(
  ctx: RequestContext,
  route: R,
  ...rest: ScopedRpcArgTuple<R>
): Promise<T>
export function scopedReadRpc(
  ctx: RequestContext,
  route: string,
  args: Record<string, unknown> = {},
): Promise<unknown> {
  return executeScopedRpc(ctx, route, args, { retry: 'read' })
}

export type ScopedRpc = <R extends string>(
  method: R,
  ...args: ScopedRpcArgTuple<R>
) => Promise<NativeRpcResult<R>>

export function accessDenied(reason: unknown) {
  if (reason instanceof Error && ['denied', 'session_changed'].includes(reason.message)) return true
  return (
    typeof reason === 'object' &&
    reason !== null &&
    (('code' in reason && ['42501', 'PT401', 'PT403', 'PGRST301'].includes(String(reason.code))) ||
      ('status' in reason && (reason.status === 401 || reason.status === 403)))
  )
}
