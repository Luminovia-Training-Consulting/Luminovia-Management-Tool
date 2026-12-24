import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { instant, nonNegativeInt, uuid as id } from '../../shared/wire/zod-primitives'
import { sessionRequestRaw } from './order-request'
import { fetchPortalQuery } from './query-client'
import { resolveCurrentSession } from './scoped-rpc'
import {
  canManageSetup,
  canResend,
  readAccounts,
  resendSetup,
  sameRecipient,
  type Person,
  type SendResult,
} from './people-directory'

const company = z.object({
  id,
  name: z.string(),
  country: z.string().nullable(),
  city: z.string().nullable(),
  industry: z.string().nullable(),
  time_zone: z.string().nullable(),
  tags: z.array(z.string()),
  archived_at: instant.nullable(),
  contact_count: nonNegativeInt.optional(),
  primary_contact_email: z.string().nullable().optional(),
  primary_contact_name: z.string().nullable().optional(),
  active_course_count: nonNegativeInt.optional(),
  active_order_count: nonNegativeInt.optional(),
  active_contract_count: nonNegativeInt.optional(),
  member_count: nonNegativeInt.optional(),
  lms_enabled: z.boolean().optional(),
})
const contact = z.object({
  id,
  organisation_id: id,
  name: z.string().nullable(),
  position: z.string().nullable(),
  email: z.string().nullable(),
  phone: z.string().nullable(),
  archived_at: instant.nullable(),
})
const employee = z.object({
  id,
  display_name: z.string(),
  active: z.boolean(),
  added_at: instant,
  can_manage: z.boolean(),
})
export type Company = z.infer<typeof company>
export type CompanyContact = z.infer<typeof contact>
export type CompanyEmployee = z.infer<typeof employee>
const participant = z.object({
  user_id: id,
  display_name: z.string(),
  luminovia_user_id: z.string(),
  joined_at: instant,
  company_reference: z.string().nullable(),
  class_name: z.string().nullable(),
})
export type CompanyParticipant = z.infer<typeof participant>
export type CompanyContext = {
  client: SupabaseClient
  session: Session
  permissions: readonly string[]
  signal: AbortSignal
  /** Set strictly by CompanySelfService after membershipCompanies verifies ownership. */
  companySelfService?: boolean
}
export type CompanySetup = 'eligible' | 'restricted' | SendResult
export const companyLimit = 250
export const employeeLimit = 25
export function companyAccess(permissions: readonly string[]) {
  return permissions.includes('organisations.manage')
}
export function rosterAccess(permissions: readonly string[]) {
  return companyAccess(permissions) && canManageSetup(permissions)
}
export function canCheckCompanySetup(company: Company, member: CompanyEmployee, actor: string) {
  return !!actor && !company.archived_at && member.active && member.can_manage && member.id !== actor
}
/** Derive up to two uppercase initials for a company Avatar fallback. */
export function companyInitials(name: string): string {
  const words = name
    .trim()
    .split(/[\s\-_/.,&]+/)
    .filter((word) => word.length > 0)
  if (!words.length) return 'U'
  if (words.length === 1) return words[0]!.slice(0, 2).toLocaleUpperCase('de')
  return (words[0]!.slice(0, 1) + words[1]!.slice(0, 1)).toLocaleUpperCase('de')
}

function ordered<T extends { id: string }>(rows: T[], after?: string) {
  let previous = after
  for (const row of rows) {
    if (previous && row.id <= previous) throw new Error('company_cursor_invalid')
    previous = row.id
  }
  return rows
}

const activeCompany = z.object({
  id,
  name: z.string(),
  country: z.string().nullable().optional(),
  city: z.string().nullable().optional(),
  industry: z.string().nullable().optional(),
  time_zone: z.string().nullable().optional(),
  tags: z.array(z.string()).optional(),
  archived_at: instant.nullable().optional(),
})
export type ActiveCompany = z.infer<typeof activeCompany>

export function companyPage(data: unknown, after?: string) {
  return ordered(z.array(company).max(companyLimit).parse(data), after)
}
export function activeCompanyPage(data: unknown, after?: string) {
  return ordered(z.array(activeCompany).max(companyLimit).parse(data), after)
}
export function contactPage(data: unknown, companyId: string, after?: string) {
  const rows = ordered(z.array(contact).max(companyLimit).parse(data), after)
  if (rows.some((row) => row.organisation_id !== companyId)) throw new Error('company_contact_mismatch')
  return rows
}

function micros(value: string) {
  const fraction = value.match(/\.(\d+)/)?.[1] ?? ''
  return BigInt(Date.parse(value)) * 1000n + BigInt(fraction.padEnd(6, '0').slice(3, 6))
}

export function employeePage(data: unknown, existing: readonly CompanyEmployee[]) {
  const page = z.object({ items: z.array(employee).max(employeeLimit), has_more: z.boolean() }).parse(data)
  if (page.has_more && !page.items.length) throw new Error('company_cursor_invalid')
  const seen = new Set(existing.map((row) => row.id))
  let previous = existing.at(-1)
  for (const row of page.items) {
    if (seen.has(row.id)) throw new Error('company_duplicate_member')
    if (previous) {
      const difference = micros(row.added_at) - micros(previous.added_at)
      if (difference > 0n || (difference === 0n && row.id >= previous.id))
        throw new Error('company_cursor_invalid')
    }
    previous = row
    seen.add(row.id)
  }
  return page
}

export function companyFailure(error: unknown) {
  const denied = error && typeof error === 'object' && 'code' in error && error.code === '42501'
  return denied || (error instanceof Error && ['denied', 'session_changed'].includes(error.message))
    ? 'denied'
    : 'unavailable'
}

type CompanyRpcName = Extract<
  import('./scoped-rpc').NativeRpcName,
  | 'organisation_directory'
  | 'company_participant_access'
  | 'company_participants'
  | 'commission_access'
  | 'company_employee_accounts'
>
async function rpc<K extends CompanyRpcName>(
  ctx: CompanyContext,
  route: K,
  args: import('./scoped-rpc').NativeRpcArgs<K>,
  allowSelfService = false,
) {
  const { client, session, signal } = ctx
  if (!companyAccess(ctx.permissions) && !(allowSelfService && ctx.companySelfService))
    throw new Error('denied')
  return sessionRequestRaw(client, session, route, args as Record<string, unknown>, signal)
}

export async function readCompanies(ctx: CompanyContext, after?: string, force = false) {
  if (!companyAccess(ctx.permissions)) throw new Error('denied')
  const cursor = after ? id.parse(after) : undefined
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: 'companies:' + (cursor ?? ''),
      ttlMs: 30_000,
      force,
      signal: ctx.signal,
    },
    async (signal) =>
      companyPage(
        await rpc({ ...ctx, signal }, 'organisation_directory', {
          p_lookup: 'companies',
          active: false,
          ...(cursor ? { after: cursor } : {}),
        }),
        cursor,
      ),
  )
}
export async function readCompanyContacts(ctx: CompanyContext, companyId: string, after?: string) {
  return contactPage(
    await rpc(ctx, 'organisation_directory', {
      p_lookup: 'contacts',
      company: id.parse(companyId),
      ...(after ? { after: id.parse(after) } : {}),
    }),
    companyId,
    after,
  )
}
export async function readCompanyParticipants(ctx: CompanyContext, company: ActiveCompany) {
  if (company.archived_at || (!ctx.permissions.includes('courses.manage') && !ctx.companySelfService))
    throw new Error('denied')
  const args = { p_organisation_id: id.parse(company.id) }
  const access = z
    .object({ organisation_id: id, standard_enabled: z.boolean() })
    .parse(await rpc(ctx, 'company_participant_access', args, true))
  if (access.organisation_id !== company.id || !access.standard_enabled) throw new Error('denied')
  const rows = z.array(participant).parse(await rpc(ctx, 'company_participants', args, true))
  if (new Set(rows.map((row) => row.user_id)).size !== rows.length)
    throw new Error('company_duplicate_member')
  return rows
}
async function checkRoster(ctx: CompanyContext) {
  if (!rosterAccess(ctx.permissions)) throw new Error('denied')
  const access = z
    .object({ can_manage_client_memberships: z.boolean() })
    .parse(await rpc(ctx, 'commission_access', {}))
  if (!access.can_manage_client_memberships) throw new Error('denied')
}
export async function readCompanyEmployees(
  ctx: CompanyContext,
  companyId: string,
  existing: readonly CompanyEmployee[],
) {
  await checkRoster(ctx)
  const previous = existing.at(-1)
  const rows = await rpc(ctx, 'company_employee_accounts', {
    p_organisation_id: id.parse(companyId),
    p_limit: employeeLimit,
    ...(previous && { p_before_at: previous.added_at, p_before_id: previous.id }),
  })
  return employeePage(rows, existing)
}

const reviewed = new WeakMap<CompanyContext, Map<string, Person>>()
/** Recheck the membership on both explicit actions. The shared mail flow resolves
 * the current account and its registered address again immediately before send. */
export async function companySetup(
  ctx: CompanyContext,
  selected: Company,
  member: CompanyEmployee,
  action: 'check' | 'send',
): Promise<CompanySetup> {
  const { client, session, permissions, signal } = ctx
  if (!canCheckCompanySetup(selected, member, session.user.id)) return 'denied'
  await checkRoster(ctx)
  const memberships = z
    .array(z.object({ organisation_id: id }))
    .max(10000)
    .parse(await rpc(ctx, 'organisation_directory', { p_lookup: 'memberships', user: id.parse(member.id) }))
  if (!memberships.some((row) => row.organisation_id === selected.id)) return 'changed'
  const page = await readAccounts(client, session, member.id, 0, signal)
  const account = page.rows[0]
  if (
    page.total !== 1 ||
    page.rows.length !== 1 ||
    !account ||
    account.id !== member.id ||
    !account.account?.roles.includes('client')
  )
    return 'changed'
  if (!canResend(account, session.user.id, permissions)) return 'restricted'
  const key = selected.id + ':' + member.id
  if (action === 'check') {
    const records = reviewed.get(ctx) ?? new Map<string, Person>()
    records.set(key, account)
    reviewed.set(ctx, records)
    return 'eligible'
  }
  const prior = reviewed.get(ctx)?.get(key)
  if (prior && !sameRecipient(prior, account)) return 'changed'
  return resendSetup(client, session, permissions, account, member.id, signal)
}

/** Removes a user's organisation link via the accounts edge function after checking membership capability. */
export async function unlinkCompanyMember(ctx: CompanyContext, companyId: string, userId: string) {
  await checkRoster(ctx)
  const targetUser = id.parse(userId)
  const targetCompany = id.parse(companyId)
  const activeSession = (await resolveCurrentSession(ctx.client, ctx.session)).session
  ctx.signal.throwIfAborted()
  const { error } = await ctx.client.functions.invoke(
    'accounts/v1/users/' + targetUser + '/organisations/' + targetCompany,
    {
      method: 'DELETE',
      signal: ctx.signal,
      headers: { Authorization: 'Bearer ' + activeSession.access_token },
    },
  )
  ctx.signal.throwIfAborted()
  if (error) throw error
}
