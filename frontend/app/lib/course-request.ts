import type { TemplateContext } from './template-library'
import { sessionRequestRaw } from './order-request'
import type { ScopedRpcArgTuple } from './scoped-rpc'

export function courseRpc<R extends string>(
  ctx: TemplateContext,
  name: R,
  ...rest: ScopedRpcArgTuple<R>
): Promise<unknown>
export function courseRpc(
  { client, session, signal }: TemplateContext,
  name: string,
  args?: Record<string, unknown>,
): Promise<unknown> {
  return sessionRequestRaw(client, session, name, args ?? {}, signal)
}
