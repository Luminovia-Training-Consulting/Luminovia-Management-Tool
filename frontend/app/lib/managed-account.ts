import { z } from 'zod'
import type { PeopleContext } from './people-details'
import type { Person } from './people-directory'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { validZone } from '../../shared/courses/dates'
import { access, issued, token, scopeList, type AccountApiScope } from '../../shared/settings/account-api'
export { accountApiScopes, type AccountApiScope } from '../../shared/settings/account-api'
const managed = z.strictObject({
  display_name: z.string().max(120),
  locale: z.enum(['de', 'en']),
  time_zone: z.string().max(128).refine(validZone),
})
export type Managed = z.infer<typeof managed>
export type AccountApi = z.infer<typeof access>
function allowed(ctx: PeopleContext, row: Person) {
  return row.account?.id === row.id && ctx.permissions.includes('users.manage')
}
export function editProfileAllowed(ctx: PeopleContext, row: Person) {
  return (
    allowed(ctx, row) &&
    row.id !== ctx.session.user.id &&
    !!row.account?.can_change_active &&
    ctx.permissions.includes('users.roles.manage') &&
    (ctx.roles.some((role) => role === 'admin' || role === 'owner') ||
      (ctx.roles.includes('management') &&
        !row.account.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')))
  )
}
export function apiAllowed(ctx: PeopleContext, row: Person) {
  return allowed(ctx, row) && ctx.roles.some((role) => role === 'admin' || role === 'owner')
}
async function request(ctx: PeopleContext, row: Person, name: string, args: Record<string, unknown> = {}) {
  const result = await scopedRpc(ctx, name, { p_user_id: z.uuid().parse(row.id), ...args })
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return result
}
export async function managedProfile(
  ctx: PeopleContext,
  row: Person,
  change?: { original: Managed; draft: Managed },
) {
  if (!editProfileAllowed(ctx, row)) throw new Error('denied')
  if (!change) return managed.parse(await request(ctx, row, 'managed_profile'))
  const expected = managed.parse(change.original)
  const patch = managed.parse({
    ...change.draft,
    display_name: z.string().trim().min(1).parse(change.draft.display_name),
  })
  const saved = managed.parse(
    await request(ctx, row, 'save_managed_profile', { p_payload: patch, p_expected: expected }),
  )
  if (
    saved.display_name !== patch.display_name ||
    saved.locale !== patch.locale ||
    saved.time_zone !== patch.time_zone
  )
    throw new Error('changed')
  return saved
}
export async function accountApi(ctx: PeopleContext, row: Person) {
  if (!apiAllowed(ctx, row)) throw new Error('denied')
  return access.parse(await request(ctx, row, 'account_api_access'))
}
function normalize(values: AccountApiScope[]) {
  const list = scopeList.parse(values)
  if (new Set(list).size !== list.length) throw new Error('invalid')
  return list.sort()
}
export async function changeScopes(
  ctx: PeopleContext,
  row: Person,
  current: AccountApi,
  scopes: AccountApiScope[],
) {
  if (!apiAllowed(ctx, row) || (!current.eligible && scopes.length)) throw new Error('denied')
  const selected = normalize(scopes)
  const result = access.parse(
    await request(ctx, row, 'set_account_api_access', {
      p_scopes: selected,
      p_expected_scopes: normalize(current.scopes),
    }),
  )
  if (normalize(result.scopes).join() !== selected.join()) throw new Error('changed')
  return result
}
export async function issueToken(
  ctx: PeopleContext,
  row: Person,
  current: AccountApi,
  scopes: AccountApiScope[],
  label: string,
  days: number,
) {
  if (
    !apiAllowed(ctx, row) ||
    !current.eligible ||
    !scopes.length ||
    scopes.some((scope) => !current.scopes.includes(scope))
  )
    throw new Error('denied')
  const selected = normalize(scopes)
  const clean = z
    .string()
    .trim()
    .min(1)
    .max(120)
    .regex(/^[^\p{Cc}]+$/u)
    .parse(label)
  const result = issued.parse(
    await request(ctx, row, 'issue_account_api_token', {
      p_label: clean,
      p_days: z.int().min(1).max(90).parse(days),
      p_scopes: selected,
    }),
  )
  if (
    !result.credential.startsWith('lvp_' + result.token.id + '_') ||
    result.token.label !== clean ||
    result.token.revoked_at ||
    normalize(result.token.scopes).join() !== selected.join()
  )
    throw new Error('changed')
  return result
}
export async function revokeToken(ctx: PeopleContext, row: Person, current: AccountApi, id: string) {
  if (!apiAllowed(ctx, row) || !current.tokens.some((item) => item.id === id && !item.revoked_at))
    throw new Error('denied')
  const result = token.parse(
    await request(ctx, row, 'revoke_account_api_token', { p_token_id: z.uuid().parse(id) }),
  )
  if (result.id !== id || !result.revoked_at) throw new Error('changed')
  return result
}
