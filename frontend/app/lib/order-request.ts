import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { assertCurrent } from './portal-setup'
import {
  RPC_TIMEOUT_MS,
  isBusyRpcError,
  sleepAbortable,
  type NativeRpcArgs,
  type NativeRpcName,
} from './scoped-rpc'

const BUSY_RETRY_DELAYS_MS = [250, 750] as const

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
  for (let attempt = 0; ; attempt++) {
    const query = client.rpc(name, args as Record<string, unknown>)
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
