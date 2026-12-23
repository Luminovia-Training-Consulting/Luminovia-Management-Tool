import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { assertCurrent } from './portal-setup'
import {
  RPC_TIMEOUT_MS,
  isBusyRpcError,
  sleepAbortable,
  type NativeRpcArgs,
  type NativeRpcName,
  type ScopedRpc,
} from './scoped-rpc'

const BUSY_RETRY_DELAYS_MS = [250, 750] as const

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
  await assertCurrent(client, session)
  signal.throwIfAborted()
  for (let attempt = 0; ; attempt++) {
    const query = client.rpc(name, args)
    const { data, error, status } = await (rowId ? query.eq('id', rowId) : query)
      .setHeader('Authorization', 'Bearer ' + session.access_token)
      .abortSignal(AbortSignal.any([signal, AbortSignal.timeout(RPC_TIMEOUT_MS)]))
    signal.throwIfAborted()
    if (!error) {
      await assertCurrent(client, session)
      signal.throwIfAborted()
      return data
    }
    const delay = BUSY_RETRY_DELAYS_MS[attempt]
    if (delay === undefined || !isBusyRpcError(error, status)) {
      throw Object.assign(new Error('request_failed'), { code: error.code, status })
    }
    await sleepAbortable(delay, signal)
    await assertCurrent(client, session)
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
