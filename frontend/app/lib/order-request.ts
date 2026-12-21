import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { assertCurrent } from './portal-setup'

export async function sessionRequest(
  client: SupabaseClient,
  session: Session,
  name: string,
  args: Record<string, unknown>,
  signal: AbortSignal,
  rowId?: string,
) {
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const query = client.rpc(name, args)
  const { data, error, status } = await (rowId ? query.eq('id', rowId) : query)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw Object.assign(new Error('request_failed'), { code: error.code, status })
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}
