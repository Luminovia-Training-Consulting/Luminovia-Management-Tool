import type { JsonValue, SaveMailConfigurationInput } from '../../shared/generated/rust'
import { z } from 'zod'
import { requireAdminRoute, type AdminContext } from './admin'
import { withReadRetry } from './read-retry'
import { scopedReadRpc, scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
const at = z.iso.datetime({ offset: true })
const status = z.enum(['pending', 'running', 'succeeded', 'failed'])
const transport = z.object({
  enabled: z.boolean(),
  host: z.string().nullable(),
  port: z.int().nullable(),
  security: z.enum(['implicit_tls', 'starttls']).nullable(),
  sender_name: z.string().nullable().optional(),
  sender_email: z.string().nullable().optional(),
  credentials_configured: z.boolean(),
  last_test: z
    .object({ status, error_code: z.string().nullable(), created_at: at, finished_at: at.nullable() })
    .nullable(),
})
const configuration = z.object({ version: z.int().nonnegative(), smtp: transport, imap: transport })
const runtime = z.object({ relay_configured: z.boolean(), invitations_enabled: z.boolean() })
const failure = z.object({
  id: z.uuid(),
  kind: z.enum(['invitation', 'course']),
  status: z.enum(['failed', 'uncertain']),
  recipient: z.string().nullable(),
  failed_at: at,
  created_at: at,
  error_code: z.string().nullable(),
  retry_allowed: z.boolean(),
})
export type MailConfig = z.infer<typeof configuration>
export type MailRuntime = z.infer<typeof runtime>
export type Delivery = z.infer<typeof failure>
export type Protocol = 'smtp' | 'imap'
export const protocols: Protocol[] = ['smtp', 'imap']
export function availableProtocols(ctx: AdminContext): Protocol[] {
  return ctx.academy ? ['smtp'] : protocols
}
export async function mailConfig(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/mail')
  return configuration.parse(await scopedReadRpc(ctx, 'get_mail_configuration'))
}
async function invoke(ctx: AdminContext, endpoint: string, body?: Record<string, unknown>) {
  requireAdminRoute(ctx, '/admin/mail')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  const call = async () => {
    const { data, error } = await ctx.client.functions.invoke(endpoint, {
      method: body ? 'POST' : 'GET',
      signal: ctx.signal,
      headers: { Authorization: 'Bearer ' + ctx.session.access_token },
      ...(body && { body }),
    })
    ctx.signal.throwIfAborted()
    if (error) throw error
    return data
  }
  const data = body ? await call() : await withReadRetry(call, { signal: ctx.signal })
  await assertCurrent(ctx.client, ctx.session)
  return data
}
export async function mailRuntime(ctx: AdminContext) {
  return runtime.parse(await invoke(ctx, 'mail-admin'))
}
export async function testMail(ctx: AdminContext, protocol: Protocol, sendToSelf = false) {
  if (sendToSelf && protocol !== 'smtp') throw new Error('denied')
  if (ctx.academy && (!ctx.academy.writable || protocol !== 'smtp')) throw new Error('denied')
  return z
    .object({ status, error_code: z.string().nullable() })
    .parse(await invoke(ctx, 'mail-admin', sendToSelf ? { protocol, send_to_self: true } : { protocol }))
}
export async function failures(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/mail')
  return z
    .array(failure)
    .max(80)
    .parse(await scopedReadRpc(ctx, 'mail_delivery_failures'))
}
export function mayRetry(ctx: AdminContext, row: Delivery) {
  if (ctx.academy) return ctx.academy.writable && row.status === 'failed' && row.retry_allowed
  return (
    ctx.permissions.includes('mail.settings.manage') &&
    row.status === 'failed' &&
    row.retry_allowed &&
    (row.kind === 'course' ||
      (ctx.permissions.includes('users.manage') && ctx.permissions.includes('users.roles.manage')))
  )
}
export async function retryDelivery(
  ctx: AdminContext,
  row: Delivery,
  request: string,
  preloadedFailures?: readonly Delivery[],
) {
  if (!mayRetry(ctx, row)) throw new Error('denied')
  const snapshot = preloadedFailures ?? (await failures(ctx))
  const fresh = snapshot.find((item) => item.id === row.id && item.kind === row.kind)
  if (
    !fresh ||
    !mayRetry(ctx, fresh) ||
    fresh.failed_at !== row.failed_at ||
    fresh.recipient !== row.recipient
  )
    throw new Error('changed')
  const key = z.uuid().parse(request)
  if (row.kind === 'course') {
    const result = await scopedRpc(ctx, 'retry_course_mail_delivery', {
      p_delivery_id: row.id,
      p_failed_at: row.failed_at,
      p_request_id: key,
    })
    if (result !== row.id) throw new Error('changed')
    return 'queued'
  }
  const response = await invoke(
    ctx,
    (ctx.academy ? 'accounts/v1/academy/invitations/' : 'accounts/v1/invitations/') + row.id + '/retry',
    {
      email: z.email().parse(row.recipient?.trim().toLowerCase()),
      idempotency_key: key,
    },
  )
  return z.object({ status: z.enum(['sent', 'already_sent', 'created', 'in_progress']) }).parse(response)
    .status
}
export function transportDraft(config: MailConfig, protocol: Protocol) {
  const value = config[protocol]
  return {
    enabled: value.enabled,
    host: value.host ?? '',
    port: String(value.port ?? (protocol === 'smtp' ? 465 : 993)),
    security: value.security ?? 'implicit_tls',
    sender_email: value.sender_email ?? '',
    sender_name: value.sender_name ?? '',
    username: '',
    password: '',
  }
}
export type MailDraft = Record<Protocol, ReturnType<typeof transportDraft>>
export function mailPayload(
  config: MailConfig,
  draft: MailDraft,
  academy = false,
): SaveMailConfigurationInput {
  function payload(protocol: Protocol): { [key: string]: JsonValue } {
    const item = draft[protocol]
    if (!item.enabled) return { enabled: false }
    const host = z
      .string()
      .trim()
      .min(1)
      .max(253)
      .regex(/^[A-Za-z0-9.-]+$/)
      .parse(item.host)
      .toLowerCase()
    const port = z.int().min(1).max(65535).parse(Number(item.port))
    const security = z.enum(['implicit_tls', 'starttls']).parse(item.security)
    if (protocol === 'imap' && port !== (security === 'implicit_tls' ? 993 : 143)) throw new Error('port')
    const username = item.username.trim()
    const password = item.password
    if (!!username !== !!password || (!username && !config[protocol].credentials_configured))
      throw new Error('credentials')
    if (!username && host !== config[protocol].host?.toLowerCase()) throw new Error('credentials')
    const out: { [key: string]: JsonValue } = { enabled: true, host, port, security }
    if (protocol === 'smtp') {
      out.sender_email = z.email().parse(item.sender_email.trim())
      out.sender_name = z.string().trim().min(1).max(120).parse(item.sender_name)
    }
    if (username) {
      out.username = username
      out.password = password
    }
    return out
  }
  return {
    p_expected_version: config.version,
    p_smtp: payload('smtp'),
    p_imap: academy ? { enabled: false } : payload('imap'),
  }
}
export async function saveMail(ctx: AdminContext, config: MailConfig, draft: MailDraft) {
  requireAdminRoute(ctx, '/admin/mail')
  if (ctx.academy && !ctx.academy.writable) throw new Error('denied')
  const result = configuration.parse(
    await scopedRpc(ctx, 'save_mail_configuration', mailPayload(config, draft, !!ctx.academy)),
  )
  if (result.version !== config.version + 1) throw new Error('changed')
  return result
}
