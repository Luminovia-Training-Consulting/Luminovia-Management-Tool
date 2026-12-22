import type { TemplateContext } from './template-library'
import { sessionRequest, type SessionRpcArgs } from './order-request'
import type { ScopedRpcArgTuple } from './scoped-rpc'
export function courseRpc<R extends string>(
  { client, session, signal }: TemplateContext,
  name: R,
  ...rest: ScopedRpcArgTuple<R>
) {
  return sessionRequest(client, session, name, (rest[0] ?? {}) as SessionRpcArgs<R>, signal)
}
