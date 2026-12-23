import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  BUSY_RETRY_DELAYS_MS,
  RPC_TIMEOUT_MS,
  isAuthTokenError,
  resolveCurrentSession,
  shouldRetryBusyRpc,
  sleepAbortable,
  type NativeRpcArgs,
  type NativeRpcName,
  type ScopedRpc,
} from './scoped-rpc'

export type SessionRpcArgs<R extends string> = [R] extends [NativeRpcName]
  ? NativeRpcArgs<R>
  : Record<string, unknown>

export async function sessionRequestRaw(
  client: SupabaseClient,
  session: Session,
  name: string,
  args: Record<string, unknown>,
  signal: AbortSignal,
  rowId?: string,
): Promise<unknown> {
  signal.throwIfAborted()
  let activeSession = (await resolveCurrentSession(client, session)).session
  signal.throwIfAborted()
  let tokenRetried = false
  let busyAttempt = 0
  for (;;) {
    const query = client.rpc(name, args)
    const { data, error, status } = await (rowId ? query.eq('id', rowId) : query)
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
    if (delay === undefined || !shouldRetryBusyRpc(error, status, args)) {
      throw Object.assign(new Error('request_failed'), { code: error.code, status })
    }
    await sleepAbortable(delay, signal)
    activeSession = (await resolveCurrentSession(client, activeSession)).session
    signal.throwIfAborted()
  }
}

export function asScopedRpc(
  fn: (name: string, args?: Record<string, unknown>) => Promise<unknown>,
): ScopedRpc {
  return fn as unknown as ScopedRpc
}

export function createScopedSessionRpc(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
): ScopedRpc {
  return asScopedRpc((name, args) => sessionRequestRaw(client, session, name, args ?? {}, signal))
}

export function sessionRequest<R extends string>(
  client: SupabaseClient,
  session: Session,
  name: R,
  args: SessionRpcArgs<R>,
  signal: AbortSignal,
  rowId?: string,
): Promise<unknown>
export function sessionRequest(
  client: SupabaseClient,
  session: Session,
  name: string,
  args: Record<string, unknown>,
  signal: AbortSignal,
  rowId?: string,
): Promise<unknown> {
  return sessionRequestRaw(client, session, name, args, signal, rowId)
}
