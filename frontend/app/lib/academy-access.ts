import { z } from 'zod'
import type { AdminContext } from './admin'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import {
  academySupportRequest,
  academySupportReply,
  type AcademySupportReply,
  type AcademySupportRequest,
} from '../../shared/settings/academy-support-schema'
export type GrantList = Extract<AcademySupportReply, { action: 'list' }>
export type Grant = GrantList['grants'][number]
export type SupportDetail = Extract<AcademySupportReply, { action: 'audit' | 'read' }>
export type AccessRequest = AcademySupportRequest
export async function supportAccess(ctx: AdminContext, request: AccessRequest, list?: GrantList) {
  const input = academySupportRequest.parse(request)
  const installation = ctx.academy?.installationId
  if (!installation || !z.uuid().safeParse(installation).success) throw new Error('denied')
  let related: Grant | undefined
  if (input.p_action !== 'list') {
    if (!list || list.installation_id !== installation) throw new Error('denied')
    if (input.p_action === 'grant') {
      if (
        !ctx.academy?.writable ||
        !list.can_issue ||
        !list.can_manage ||
        (input.p_payload.scope === 'course') !== !!input.p_payload.course_id
      )
        throw new Error('denied')
    } else {
      related = list.grants.find((item) => item.id === input.p_payload.id)
      if (!related) throw new Error('denied')
      if (input.p_action === 'revoke' && (!list.can_manage || related.status !== 'active'))
        throw new Error('denied')
      if (
        input.p_action === 'read' &&
        (!list.can_read ||
          related.grantee_id !== ctx.session.user.id ||
          related.status !== 'active' ||
          Date.parse(related.expires_at) <= Date.now())
      )
        throw new Error('denied')
    }
  }
  const reply = academySupportReply.parse(await scopedRpc(ctx, 'academy_support_access', input))
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  if (reply.installation_id !== installation || reply.action !== input.p_action) throw new Error('changed')
  if (input.p_action !== 'list' && reply.action !== 'list' && reply.id !== input.p_payload.id)
    throw new Error('changed')
  if (
    reply.action === 'read' &&
    (!related ||
      reply.diagnostic.scope !== related.scope ||
      Date.parse(reply.expires_at) !== Date.parse(related.expires_at) ||
      Date.parse(reply.expires_at) <= Date.now() ||
      (reply.diagnostic.scope === 'course' && reply.diagnostic.course_id !== related.course_id))
  )
    throw new Error('changed')
  return reply
}
