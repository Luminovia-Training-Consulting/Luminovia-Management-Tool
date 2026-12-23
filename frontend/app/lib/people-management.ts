import { z } from 'zod'
import { deCollator } from './format-cache'
import type { PeopleContext } from './people-details'
import { peopleAccess, type Person } from './people-directory'
import { assertCurrent } from './portal-setup'
import { invalidateQueryCache } from './query-cache'
import { scopedRpc, type RequestContext } from './scoped-rpc'
export const roleNames: Record<string, string> = {
  admin: 'Administration',
  management: 'Management',
  owner: 'Inhaber',
  lecturer: 'Dozent',
  senior_lecturer: 'Senior-Dozent',
  client: 'Unternehmen',
  participant: 'Teilnehmer',
  guest: 'Gast',
}
const role = z.enum([
  'admin',
  'owner',
  'management',
  'senior_lecturer',
  'lecturer',
  'client',
  'participant',
  'guest',
])
const roles = z
  .array(role)
  .max(8)
  .refine((rows) => new Set(rows).size === rows.length)
const catalogue = z.array(z.object({ role, assignable: z.boolean() })).max(8)
const company = z.object({ id: z.uuid(), name: z.string() })
export type AccountCompany = z.infer<typeof company>
const invite = z.object({
  email: z.email().max(254),
  display_name: z.string().max(120),
  role,
  organisation_id: z.uuid().nullable(),
  idempotency_key: z.uuid(),
})
const invitation = z.object({
  status: z.enum(['sent', 'already_sent', 'in_progress', 'throttled', 'idempotency_conflict', 'failed']),
})

export function canEditRoles(ctx: PeopleContext, person?: Person) {
  if (!peopleAccess(ctx.roles, ctx.permissions, undefined).resend) return false
  if (!person) return true
  if (!person.account || person.account.id !== person.id) return false
  return person.id === ctx.session.user.id
    ? person.account.roles.some((r) => r === 'admin' || r === 'owner') &&
        ctx.roles.some((r) => r === 'admin' || r === 'owner')
    : person.account.can_assign_roles
}
async function account(
  ctx: PeopleContext,
  path: string,
  method: 'GET' | 'PUT' | 'POST' | 'DELETE',
  body?: Record<string, unknown>,
) {
  if (!canEditRoles(ctx)) throw new Error('denied')
  const { client, signal, session } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client.functions.invoke('accounts/v1/' + path, {
    method,
    signal,
    headers: { Authorization: 'Bearer ' + session.access_token },
    ...(body && { body }),
  })
  signal.throwIfAborted()
  if (error) {
    if (path === 'invitations' && error.context instanceof Response) {
      const receipt = invitation.safeParse(await error.context.clone().json())
      if (
        receipt.success &&
        ['failed', 'throttled', 'idempotency_conflict', 'in_progress'].includes(receipt.data.status)
      )
        return receipt.data
    }
    throw error
  }
  return data
}
export async function accountRoles(ctx: PeopleContext, person?: Person) {
  if (!canEditRoles(ctx, person)) throw new Error('denied')
  const data = catalogue.parse(await account(ctx, 'roles', 'GET'))
  const own = person?.id === ctx.session.user.id
  return data
    .filter(
      (item) =>
        item.assignable &&
        (!own || ['admin', 'owner', 'management', 'lecturer', 'participant', 'client'].includes(item.role)),
    )
    .map((item) => item.role)
}
async function membershipGrant(ctx: PeopleContext) {
  if (!canEditRoles(ctx)) throw new Error('denied')
  z.object({ can_manage_client_memberships: z.literal(true) }).parse(
    await scopedRpc(ctx, 'commission_access'),
  )
}
export async function accountCompanies(ctx: PeopleContext) {
  await membershipGrant(ctx)
  return activeCompanies(ctx)
}
export async function activeCompanies(ctx: RequestContext) {
  const rows: AccountCompany[] = []
  let after: string | undefined
  for (;;) {
    const page = z
      .array(company)
      .max(250)
      .parse(
        await scopedRpc(ctx, 'organisation_directory', {
          p_lookup: 'companies',
          active: true,
          after: after ?? null,
        }),
      )
    for (const row of page) {
      if (after && row.id <= after) throw new Error('invalid_cursor')
      rows.push(row)
      after = row.id
    }
    if (page.length < 250) return rows.sort((a, b) => deCollator.compare(a.name, b.name))
  }
}
export async function provisionCompany(ctx: PeopleContext, name: string, request: string) {
  if (!ctx.permissions.includes('organisations.manage')) throw new Error('denied')
  const payload = {
    p_name: z.string().trim().min(1).max(200).parse(name),
    p_request_id: z.uuid().parse(request),
  }
  await membershipGrant(ctx)
  return z.uuid().parse(await scopedRpc(ctx, 'create_account_organisation', payload))
}
export async function roleChange(ctx: PeopleContext, row: Person, draft: string[], organisation: string) {
  if (!canEditRoles(ctx, row) || !row.account) throw new Error('denied')
  const previous = roles.parse(row.account.roles)
  const next = roles.parse(draft)
  const editable = await accountRoles(ctx, row)
  if (
    !next.length ||
    [...previous, ...next].some(
      (key) => previous.includes(key) !== next.includes(key) && !editable.includes(key),
    )
  )
    throw new Error('denied')
  const companyId =
    next.includes('client') && !previous.includes('client') ? z.uuid().parse(organisation) : null
  if (companyId) await membershipGrant(ctx)
  if (ctx.session.user.id === row.id) {
    await scopedRpc(ctx, 'set_account_roles_checked', {
      p_user_id: row.id,
      p_roles: next,
      p_expected_roles: previous,
      p_organisation_id: companyId,
      p_participant_organisation_id: null,
      p_participant_class_id: null,
    })
  } else {
    await account(ctx, 'users/' + z.uuid().parse(row.id) + '/roles', 'PUT', {
      roles: next,
      expected_roles: previous,
      ...(companyId && { organisation_id: companyId }),
    })
  }
  invalidateQueryCache('profile:roles')
}
export async function invitePerson(
  ctx: PeopleContext,
  fields: { email: string; name: string; role: string; organisation: string },
  request: string,
) {
  const input = invite.parse({
    email: fields.email.trim().toLowerCase(),
    display_name: fields.name.trim(),
    role: fields.role,
    organisation_id: fields.role === 'client' ? fields.organisation : null,
    idempotency_key: request,
  })
  if (!(await accountRoles(ctx)).includes(input.role)) throw new Error('denied')
  if (input.organisation_id) await membershipGrant(ctx)
  return invitation.parse(await account(ctx, 'invitations', 'POST', input)).status
}
export async function accountLinks(ctx: PeopleContext, row: Person) {
  if (!canEditRoles(ctx, row) || !row.account?.active || !row.account.roles.includes('client'))
    throw new Error('denied')
  await membershipGrant(ctx)
  return z
    .array(z.object({ organisation_id: z.uuid() }))
    .parse(await scopedRpc(ctx, 'organisation_directory', { p_lookup: 'memberships', user: row.id }))
    .map((link) => link.organisation_id)
}
export async function changeLink(ctx: PeopleContext, row: Person, companyId: string, remove: boolean) {
  const linked = await accountLinks(ctx, row)
  if (linked.includes(companyId) !== remove) throw new Error('changed')
  await account(
    ctx,
    'users/' + z.uuid().parse(row.id) + '/organisations/' + z.uuid().parse(companyId),
    remove ? 'DELETE' : 'PUT',
  )
}
