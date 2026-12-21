import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { assertCurrent } from './portal-setup'

export type RequestContext = {
  client: SupabaseClient
  session: Session
  signal: AbortSignal
  permissions: readonly string[]
}

export async function scopedRpc(ctx: RequestContext, route: string, args: Record<string, unknown> = {}) {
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

export type ScopedRpc = (method: string, args: Record<string, unknown>) => Promise<unknown>

export function accessDenied(reason: unknown) {
  if (reason instanceof Error && ['denied', 'session_changed'].includes(reason.message)) return true
  return (
    typeof reason === 'object' &&
    reason !== null &&
    (('code' in reason && ['42501', 'PT401', 'PT403', 'PGRST301'].includes(String(reason.code))) ||
      ('status' in reason && (reason.status === 401 || reason.status === 403)))
  )
}
