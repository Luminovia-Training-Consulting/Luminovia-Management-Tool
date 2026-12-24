import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  executeScopedRpc,
  type NativeRpcArgs,
  type NativeRpcName,
  type NativeRpcResult,
  type ScopedRpc,
} from './scoped-rpc'

export type SessionRpcArgs<R extends string> = [R] extends [NativeRpcName]
  ? NativeRpcArgs<R>
  : Record<string, unknown>

function wrapRequestError(error: unknown, status: number | undefined): Error {
  const code = typeof error === 'object' && error !== null && 'code' in error ? error.code : undefined
  return Object.assign(new Error('request_failed'), { code, status })
}

export function sessionRequestRaw(
  client: SupabaseClient,
  session: Session,
  name: string,
  args: Record<string, unknown>,
  signal: AbortSignal,
  rowId?: string,
): Promise<unknown> {
  return executeScopedRpc({ client, session, signal, permissions: [] }, name, args, {
    rowId,
    wrapError: wrapRequestError,
  })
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

export function sessionRequest<R extends string, T = NativeRpcResult<R>>(
  client: SupabaseClient,
  session: Session,
  name: R,
  args: SessionRpcArgs<R>,
  signal: AbortSignal,
  rowId?: string,
): Promise<T>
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

export function sessionReadRequest<R extends string, T = NativeRpcResult<R>>(
  client: SupabaseClient,
  session: Session,
  name: R,
  args: SessionRpcArgs<R>,
  signal: AbortSignal,
  rowId?: string,
): Promise<T>
export function sessionReadRequest(
  client: SupabaseClient,
  session: Session,
  name: string,
  args: Record<string, unknown>,
  signal: AbortSignal,
  rowId?: string,
): Promise<unknown> {
  return executeScopedRpc({ client, session, signal, permissions: [], retry: 'read' }, name, args, {
    rowId,
    wrapError: wrapRequestError,
  })
}
