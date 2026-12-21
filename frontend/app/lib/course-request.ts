import type { TemplateContext } from './template-library'
import { sessionRequest } from './order-request'
export function courseRpc(
  { client, session, signal }: TemplateContext,
  name: string,
  args: Record<string, unknown> = {},
) {
  return sessionRequest(client, session, name, args, signal)
}
