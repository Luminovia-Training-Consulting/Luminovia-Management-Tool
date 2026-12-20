import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'

export const peopleLimit = 200
const readiness = z.object({
  confirmed_after_invite: z.boolean().nullable(),
  setup: z.boolean(),
  booking: z.enum(['setup', 'cv', 'contract', 'ready']),
})
const person = z.object({
  id: z.uuid(),
  luminovia_user_id: z.string().nullable(),
  display_name: z.string(),
  bio_de: z.string().nullable(),
  bio_en: z.string().nullable(),
  country: z.string(),
  readiness: readiness.optional(),
})
const list = z.array(person).max(peopleLimit)
export const accountLimit = 25
const account = z.object({
  id: z.uuid(),
  luminovia_user_id: z.string().nullable(),
  display_name: z.string(),
  roles: z.array(z.string()),
  active: z.boolean(),
  can_assign_roles: z.boolean(),
  can_resend_setup: z.boolean().optional(),
})
const accountPage = z.object({
  items: z.array(account).max(accountLimit),
  total: z.number().int().nonnegative(),
  offset: z.number().int().nonnegative(),
  limit: z.literal(accountLimit),
})
const targetAccount = z.object({
  items: z.tuple([
    z.object({
      id: z.uuid(),
      active: z.literal(true),
      can_assign_roles: z.literal(true),
      can_resend_setup: z.literal(true),
      roles: z.array(z.string()),
      email: z.email(),
    }),
  ]),
})
export type Person = z.infer<typeof person> & { account?: z.infer<typeof account> }
export type SendResult = 'requested' | 'unavailable' | 'denied' | 'changed'

export function canInspect(permissions: readonly string[]) {
  return permissions.includes('users.manage') && permissions.includes('contracts.read')
}

export function canManageSetup(permissions: readonly string[]) {
  return permissions.includes('users.manage') && permissions.includes('users.roles.manage')
}

function eligibleRoles(roles: string[]) {
  return (
    roles.length > 0 &&
    roles.every((role) => ['client', 'lecturer', 'senior_lecturer', 'guest', 'participant'].includes(role))
  )
}

export function canResend(row: Person, actor: string, permissions: readonly string[]) {
  if (!actor || actor === row.id || !canManageSetup(permissions)) return false
  if (row.account)
    return (
      row.account.id === row.id &&
      row.account.active &&
      row.account.can_assign_roles &&
      row.account.can_resend_setup === true &&
      eligibleRoles(row.account.roles)
    )
  return (
    canInspect(permissions) &&
    row.readiness?.setup === false &&
    row.readiness.booking === 'setup' &&
    typeof row.readiness.confirmed_after_invite === 'boolean'
  )
}

export async function readPeople(client: SupabaseClient, search: string, signal: AbortSignal) {
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('people_directory', {
      p_search: search.trim(),
      p_label: '',
      p_topic_id: null,
    })
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  const rows = list.parse(data)
  if (new Set(rows.map((row) => row.id)).size !== rows.length) throw new Error('duplicate_person')
  return rows
}

/** Parse only visible directory fields. Do not retain account emails on the page. */
export async function readAccounts(
  client: SupabaseClient,
  expected: Session,
  search: string,
  offset: number,
  signal: AbortSignal,
) {
  await assertCurrent(client, expected)
  signal.throwIfAborted()
  const { data, error } = await client.functions.invoke(
    'accounts/v1/users?q=' +
      encodeURIComponent(search.trim()) +
      '&limit=' +
      accountLimit +
      '&offset=' +
      offset,
    {
      method: 'GET',
      signal,
      headers: { Authorization: 'Bearer ' + expected.access_token },
    },
  )
  signal.throwIfAborted()
  if (error) throw error
  const page = accountPage.parse(data)
  if (page.offset !== offset) throw new Error('invalid_account_page')
  const rows: Person[] = page.items.map((account) => ({
    id: account.id,
    display_name: account.display_name,
    luminovia_user_id: account.luminovia_user_id,
    country: '',
    bio_de: null,
    bio_en: null,
    account,
  }))
  return { rows, total: page.total }
}

/** Resolve the recipient only on demand. No email, token or delivery payload is returned to the page. */
export async function resendSetup(
  client: SupabaseClient,
  expected: Session,
  permissions: readonly string[],
  row: Person,
  search: string,
  signal: AbortSignal,
): Promise<SendResult> {
  const actor = expected.user.id
  if (!canResend(row, actor, permissions)) return 'denied'
  try {
    await assertCurrent(client, expected)
    const fresh = row.account
      ? row
      : (await readPeople(client, search, signal)).find((item) => item.id === row.id)
    if (!fresh || !canResend(fresh, actor, permissions)) return 'changed'
    const result = await client.functions.invoke(
      'accounts/v1/users?q=' + encodeURIComponent(fresh.id) + '&limit=1&offset=0',
      {
        method: 'GET',
        signal,
        headers: { Authorization: 'Bearer ' + expected.access_token },
      },
    )
    if (result.error) return 'unavailable'
    const parsed = targetAccount.safeParse(result.data)
    if (!parsed.success) return 'denied'
    const target = parsed.data.items[0]
    if (target.id !== fresh.id || !eligibleRoles(target.roles)) return 'denied'
    if (!row.account && !target.roles.some((role) => role === 'lecturer' || role === 'senior_lecturer'))
      return 'denied'
    await assertCurrent(client, expected)
    signal.throwIfAborted()
    const { error } = await client.auth.resetPasswordForEmail(target.email, {
      redirectTo: window.location.origin + '/auth/callback?setup=1',
    })
    return error ? 'unavailable' : 'requested'
  } catch {
    return 'unavailable'
  }
}
