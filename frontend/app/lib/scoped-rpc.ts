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

export type ScopedRpcArgTuple<R extends string> = R extends NativeRpcName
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

export async function scopedRpc<R extends string>(
  ctx: RequestContext,
  route: R,
  ...rest: ScopedRpcArgTuple<R>
): Promise<unknown> {
  const args = (rest[0] ?? {}) as Record<string, unknown>
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc(route, args)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  return data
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
