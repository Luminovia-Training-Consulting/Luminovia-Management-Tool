import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { assertCurrent } from './portal-setup'
import type { NativeRpcArgs, NativeRpcName } from './scoped-rpc'

export type SessionRpcArgs<R extends string> = R extends NativeRpcName
  ? NativeRpcArgs<R>
  : Record<string, unknown>

export async function sessionRequest<R extends string>(
  client: SupabaseClient,
  session: Session,
  name: R,
  args: SessionRpcArgs<R>,
  signal: AbortSignal,
  rowId?: string,
) {
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const query = client.rpc(name, args as Record<string, unknown>)
  const { data, error, status } = await (rowId ? query.eq('id', rowId) : query)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw Object.assign(new Error('request_failed'), { code: error.code, status })
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}
