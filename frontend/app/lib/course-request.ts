import type { TemplateContext } from './template-library'
import { sessionRequestRaw } from './order-request'
import type { NativeRpcResult, ScopedRpcArgTuple } from './scoped-rpc'

export function courseRpc<R extends string, T = NativeRpcResult<R>>(
  ctx: TemplateContext,
  name: R,
  ...rest: ScopedRpcArgTuple<R>
): Promise<T>
export function courseRpc(
  { client, session, signal }: TemplateContext,
  name: string,
  args?: Record<string, unknown>,
): Promise<unknown> {
  return sessionRequestRaw(client, session, name, args ?? {}, signal)
}
