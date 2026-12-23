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

const BUSY_RETRY_DELAYS_MS = [250, 750] as const
/** Upper bound per RPC attempt so loading states can never hang on a stalled connection. */
export const RPC_TIMEOUT_MS = 30_000

export function isBusyRpcError(error: unknown, status?: number): boolean {
  if (typeof error !== 'object' || error === null) return false
  const effectiveStatus = status ?? ('status' in error ? Number(error.status) : undefined)
  if (effectiveStatus !== 503) return false
  const code = 'code' in error && typeof error.code === 'string' ? error.code : ''
  if (code === 'finance_busy' || code === 'import_busy') return true
  const message = 'message' in error && typeof error.message === 'string' ? error.message : ''
  return message.includes('finance_busy') || message.includes('import_busy')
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
  await assertCurrent(client, session)
  signal.throwIfAborted()
  for (let attempt = 0; ; attempt++) {
    const { data, error, status } = await client
      .rpc(route, args)
      .setHeader('Authorization', 'Bearer ' + session.access_token)
      .abortSignal(AbortSignal.any([signal, AbortSignal.timeout(RPC_TIMEOUT_MS)]))
    signal.throwIfAborted()
    if (!error) return data
    const delay = BUSY_RETRY_DELAYS_MS[attempt]
    if (delay === undefined || !isBusyRpcError(error, status)) throw error
    await sleepAbortable(delay, signal)
    await assertCurrent(client, session)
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
