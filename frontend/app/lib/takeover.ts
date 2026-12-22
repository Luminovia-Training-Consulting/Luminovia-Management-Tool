import type { TakeoverTargetKind } from '../../shared/generated/rust'
import { z } from 'zod'
import type { RequestContext } from './scoped-rpc'
import { scopedRpc } from './scoped-rpc'
import { readProfileRoles } from './profile'
import { assertCurrent } from './portal-setup'
export type TakeoverKind = TakeoverTargetKind
export function canManageTakeover(
  roles: readonly string[],
  permissions: readonly string[],
  kind: TakeoverKind,
): boolean {
  return (
    (roles.includes('admin') || roles.includes('owner')) &&
    permissions.includes(kind === 'lecturer' ? 'users.manage' : 'organisations.manage')
  )
}
export async function takeover(ctx: RequestContext, kind: TakeoverKind, id: string, expected?: boolean) {
  if (!ctx.permissions.includes(kind === 'lecturer' ? 'users.manage' : 'organisations.manage'))
    throw new Error('denied')
  const roles = await readProfileRoles(ctx.client, ctx.session, ctx.signal)
  if (!canManageTakeover(roles, ctx.permissions, kind)) throw new Error('denied')
  const target = { p_id: z.uuid().parse(id), p_kind: kind }
  const data =
    expected === undefined
      ? await scopedRpc(ctx, 'takeover_exemption', target)
      : await scopedRpc(ctx, 'set_takeover_exemption', {
          ...target,
          p_expected: expected,
          p_exempt: !expected,
        })
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  const saved = z.boolean().parse(data)
  if (expected !== undefined && expected === saved) throw new Error('changed')
  return saved
}
