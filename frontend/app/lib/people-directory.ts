import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { PeopleDirectoryInput } from '../../shared/generated/rust'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'

export type { PeopleDirectoryInput }

export const peopleLimit = 200
const readiness = z.object({
  confirmed_after_invite: z.boolean().nullable(),
  setup: z.boolean(),
  booking: z.enum(['setup', 'cv', 'contract', 'ready']),
})
const personTopic = z.object({
  id: z.string(),
  label_de: z.string().nullish(),
  label_en: z.string().nullish(),
  kind: z.string().optional(),
  verified: z.boolean().optional(),
})
const person = z.object({
  id: z.uuid(),
  luminovia_user_id: z.string().nullable(),
  display_name: z.string(),
  bio_de: z.string().nullable(),
  bio_en: z.string().nullable(),
  time_zone: z.string().nullish(),
  country: z.string(),
  languages: z.array(z.string()).optional(),
  labels: z.array(z.string()).optional(),
  topics: z.array(personTopic).optional(),
  rating_average: z.number().optional(),
  review_count: z.number().int().nonnegative().optional(),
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
  can_change_active: z.boolean().optional(),
  can_resend_setup: z.boolean().optional(),
  email: z.string().nullish(),
  email_confirmed_at: z.string().nullish(),
  last_sign_in_at: z.string().nullish(),
  invite_status: z.string().nullish(),
  invite_sent_at: z.string().nullish(),
})
export type AccountStatusMeta = {
  email?: string | null
  email_confirmed_at?: string | null
  last_sign_in_at?: string | null
  invite_status?: string | null
  invite_sent_at?: string | null
}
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

// Keep a comparison value only for the lifetime of the selected account.
const recipient = new WeakMap<object, string>()
export function sameRecipient(a: Person, b: Person) {
  const left = a.account
  const right = b.account
  return (
    !!left &&
    !!right &&
    left.id === right.id &&
    recipient.has(left) &&
    recipient.get(left) === recipient.get(right) &&
    left.roles.length === right.roles.length &&
    left.roles.every((role) => right.roles.includes(role))
  )
}
async function addressKey(email: string) {
  return new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(email))).join(',')
}

export function peopleAccess(roles: readonly string[], permissions: readonly string[], view: unknown) {
  const company = roles.includes('client')
  const staff = roles.some((role) =>
    ['management', 'admin', 'owner', 'lecturer', 'senior_lecturer'].includes(role),
  )
  const manager = roles.some((role) => ['management', 'admin', 'owner'].includes(role))
  return {
    company,
    feedback: company && (view === 'feedback' || (!staff && view !== 'booked')),
    inspect: manager && canInspect(permissions),
    accounts: manager && permissions.includes('users.manage'),
    resend: manager && canManageSetup(permissions),
    evidence:
      manager && permissions.includes('users.manage') && permissions.includes('qualifications.verify'),
  }
}

export function canInspect(permissions: readonly string[]) {
  return permissions.includes('users.manage') && permissions.includes('contracts.read')
}

export function canManageSetup(permissions: readonly string[]) {
  return permissions.includes('users.manage') && permissions.includes('users.roles.manage')
}

function eligibleRoles(roles: string[]) {
  return (
    roles.length > 0 &&
    roles.every((role) =>
      ['client', 'lecturer', 'senior_lecturer', 'guest', 'participant', 'management'].includes(role),
    )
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

export async function readPeople(
  client: SupabaseClient,
  search: string,
  signal: AbortSignal,
  session?: Session,
  topicId: string | null = null,
) {
  signal.throwIfAborted()
  const request = client.rpc('people_directory', {
    p_search: search.trim(),
    p_label: '',
    p_topic_id: topicId,
  })
  if (session) request.setHeader('Authorization', 'Bearer ' + session.access_token)
  const { data, error } = await request.abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  const rows = list.parse(data)
  if (new Set(rows.map((row) => row.id)).size !== rows.length) throw new Error('duplicate_person')
  return rows
}

/** Parse visible directory fields including email and confirmation metadata for account management. */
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
  if (new Set(page.items.map((row) => row.id)).size !== page.items.length) throw new Error('duplicate_person')
  const rows: Person[] = await Promise.all(
    page.items.map(async (item) => {
      const account = { ...item }
      if (account.can_resend_setup) {
        if (account.email && z.email().safeParse(account.email).success)
          recipient.set(account, await addressKey(account.email))
        else account.can_resend_setup = false
      }
      return {
        id: account.id,
        display_name: account.display_name,
        luminovia_user_id: account.luminovia_user_id,
        country: '',
        bio_de: null,
        bio_en: null,
        account,
      }
    }),
  )
  signal.throwIfAborted()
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
      : (await readPeople(client, search, signal, expected)).find((item) => item.id === row.id)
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
    if (
      row.account &&
      (recipient.get(row.account) !== (await addressKey(target.email)) ||
        target.roles.length !== row.account.roles.length ||
        !row.account.roles.every((role) => target.roles.includes(role)))
    )
      return 'changed'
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
