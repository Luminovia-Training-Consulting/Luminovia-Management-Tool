import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { PeopleDirectoryInput } from '../../shared/generated/rust'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { withReadRetry } from './read-retry'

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
export const accountBatchLimit = 100
export const accountScanCap = 1000
const account = z.object({
  id: z.uuid(),
  luminovia_user_id: z.string().nullable(),
  display_name: z.string(),
  roles: z.array(z.string()),
  active: z.boolean(),
  can_assign_roles: z.boolean(),
  can_change_active: z.boolean().optional(),
  can_resend_setup: z.boolean().optional(),
  setup_pending: z.boolean().optional(),
  email: z.string().nullish(),
  email_confirmed_at: z.string().nullish(),
  last_sign_in_at: z.string().nullish(),
  invite_status: z.string().nullish(),
  invite_sent_at: z.string().nullish(),
})
export type AccountItem = z.infer<typeof account>
export type AccountStatusMeta = {
  email?: string | null
  email_confirmed_at?: string | null
  last_sign_in_at?: string | null
  invite_status?: string | null
  invite_sent_at?: string | null
}
export type AccountFilters = {
  status: 'all' | 'active' | 'blocked'
  role: string
  confirmation: 'all' | 'confirmed' | 'pending' | 'failed'
}
const accountPage = z.object({
  items: z.array(account).max(accountLimit),
  total: z.number().int().nonnegative(),
  offset: z.number().int().nonnegative(),
  limit: z.literal(accountLimit),
})
const batchAccountPage = z.object({
  items: z.array(account).max(accountBatchLimit),
  total: z.number().int().nonnegative(),
  offset: z.number().int().nonnegative(),
  limit: z.number().int().min(1).max(accountBatchLimit),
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
export type Person = z.infer<typeof person> & { account?: AccountItem }
export type SendResult = 'requested' | 'unavailable' | 'denied' | 'changed'

export function accountConfirmationBucket(row: Person): 'confirmed' | 'pending' | 'failed' {
  if (row.account?.email_confirmed_at) return 'confirmed'
  if (row.account?.invite_status === 'failed') return 'failed'
  return 'pending'
}

export function matchesAccountFilters(
  row: Person,
  filters: AccountFilters,
  ignore?: keyof AccountFilters,
): boolean {
  if (!row.account) return false
  if (ignore !== 'status' && filters.status !== 'all') {
    const wantActive = filters.status === 'active'
    if (row.account.active !== wantActive) return false
  }
  if (ignore !== 'role' && filters.role) {
    if (!row.account.roles.includes(filters.role)) return false
  }
  if (ignore !== 'confirmation' && filters.confirmation !== 'all') {
    if (accountConfirmationBucket(row) !== filters.confirmation) return false
  }
  return true
}

export function computeAccountFilterCounts(rows: readonly Person[], filters: AccountFilters) {
  let active = 0
  let blocked = 0
  let confirmed = 0
  let pending = 0
  let failed = 0
  let total = 0
  for (const row of rows) {
    if (!row.account) continue
    if (matchesAccountFilters(row, filters)) total++
    if (matchesAccountFilters(row, filters, 'status')) {
      if (row.account.active) active++
      else blocked++
    }
    if (matchesAccountFilters(row, filters, 'confirmation')) {
      const bucket = accountConfirmationBucket(row)
      if (bucket === 'confirmed') confirmed++
      else if (bucket === 'failed') failed++
      else pending++
    }
  }
  return { active, blocked, confirmed, pending, failed, total }
}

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

/** Hydrate parsed account items into directory rows and record recipient fingerprints for resend verification. */
export async function hydrateAccounts(items: readonly AccountItem[]): Promise<Person[]> {
  return Promise.all(
    items.map(async (item) => {
      const normalized = { ...item }
      if (normalized.can_resend_setup) {
        if (normalized.email && z.email().safeParse(normalized.email).success) {
          recipient.set(normalized, await addressKey(normalized.email))
        } else {
          normalized.can_resend_setup = false
        }
      }
      return {
        id: normalized.id,
        display_name: normalized.display_name,
        luminovia_user_id: normalized.luminovia_user_id,
        country: '',
        bio_de: null,
        bio_en: null,
        account: normalized,
      }
    }),
  )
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
  const data = await withReadRetry(
    async () => {
      const request = client.rpc('people_directory', {
        p_search: search.trim(),
        p_label: '',
        p_topic_id: topicId,
      })
      if (session) request.setHeader('Authorization', 'Bearer ' + session.access_token)
      const { data, error, status } = await request.abortSignal(signal)
      signal.throwIfAborted()
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
  const rows = list.parse(data)
  if (new Set(rows.map((row) => row.id)).size !== rows.length) throw new Error('duplicate_person')
  return rows
}

async function attachProblemDetails(error: unknown): Promise<void> {
  if (typeof error !== 'object' || error === null || !Object.isExtensible(error)) return
  const response = 'context' in error && error.context instanceof Response ? error.context : undefined
  if (!response) return
  const bodyJson = await response
    .clone()
    .json()
    .catch(() => null)
  const problem = bodyJson && typeof bodyJson === 'object' ? (bodyJson as Record<string, unknown>) : undefined
  const target = error as Record<string, unknown>
  const status =
    typeof problem?.status === 'number' && Number.isFinite(problem.status) ? problem.status : response.status
  if (target.status === undefined) target.status = status
  for (const key of ['detail', 'error', 'code', 'type'] as const) {
    if (typeof problem?.[key] === 'string' && target[key] === undefined) {
      target[key] = problem[key]
    }
  }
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
  const data = await withReadRetry(
    async () => {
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
      if (error) {
        await attachProblemDetails(error)
        throw error
      }
      return data
    },
    { signal },
  )
  const page = accountPage.parse(data)
  if (page.offset !== offset) throw new Error('invalid_account_page')
  if (new Set(page.items.map((row) => row.id)).size !== page.items.length) throw new Error('duplicate_person')
  const rows = await hydrateAccounts(page.items)
  signal.throwIfAborted()
  return { rows, total: page.total }
}

/** Load accounts in retryable batches up to cap and hydrate each item so resend checks stay valid while filtered. */
export async function readAllAccounts(
  client: SupabaseClient,
  expected: Session,
  search: string,
  signal: AbortSignal,
  options?: { cap?: number },
): Promise<{ rows: Person[]; total: number; capped: boolean }> {
  await assertCurrent(client, expected)
  signal.throwIfAborted()
  const cap = options?.cap ?? accountScanCap
  const collected: AccountItem[] = []
  const seen = new Set<string>()
  let cursor = 0
  let knownTotal = Infinity
  let capped = false
  while (cursor < knownTotal && collected.length < cap) {
    const data = await withReadRetry(
      async () => {
        const { data, error } = await client.functions.invoke(
          'accounts/v1/users?q=' +
            encodeURIComponent(search.trim()) +
            '&limit=' +
            accountBatchLimit +
            '&offset=' +
            cursor,
          {
            method: 'GET',
            signal,
            headers: { Authorization: 'Bearer ' + expected.access_token },
          },
        )
        signal.throwIfAborted()
        if (error) {
          await attachProblemDetails(error)
          throw error
        }
        return data
      },
      { signal },
    )
    const parsed = batchAccountPage.parse(data)
    if (parsed.offset !== cursor) throw new Error('invalid_account_page')
    knownTotal = parsed.total
    for (const item of parsed.items) {
      if (seen.has(item.id)) continue
      seen.add(item.id)
      collected.push(item)
      if (collected.length >= cap) break
    }
    cursor += parsed.items.length
    if (parsed.items.length === 0 || parsed.items.length < parsed.limit) break
  }
  if (cursor < knownTotal) capped = true
  const rows = await hydrateAccounts(collected)
  signal.throwIfAborted()
  return { rows, total: Number.isFinite(knownTotal) ? knownTotal : rows.length, capped }
}

/** Resolve the recipient only on demand. No email, token or delivery payload is returned to the page. */
export async function resendSetup(
  client: SupabaseClient,
  expected: Session,
  permissions: readonly string[],
  row: Person,
  search: string,
  signal: AbortSignal,
  topicId: string | null = null,
): Promise<SendResult> {
  const actor = expected.user.id
  if (!canResend(row, actor, permissions)) return 'denied'
  try {
    await assertCurrent(client, expected)
    const fresh = row.account
      ? row
      : (await readPeople(client, search, signal, expected, topicId)).find((item) => item.id === row.id)
    if (!fresh || !canResend(fresh, actor, permissions)) return 'changed'
    const result = await withReadRetry(
      async () => {
        const response = await client.functions.invoke(
          'accounts/v1/users?q=' + encodeURIComponent(fresh.id) + '&limit=1&offset=0',
          {
            method: 'GET',
            signal,
            headers: { Authorization: 'Bearer ' + expected.access_token },
          },
        )
        signal.throwIfAborted()
        if (response.error) throw response.error
        return response
      },
      { signal },
    ).catch(() => ({ data: null, error: true }))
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
