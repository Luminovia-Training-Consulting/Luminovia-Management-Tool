import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import {
  readAcademyAdmin,
  changeAccount,
  changeGrant,
  createAcademyEntry,
  creationError,
  type AdminContext,
  type Grants,
  type Registration,
} from '../app/lib/academy-admin'
const target = '80c3c863-458b-44c5-918e-bcb6cd6b7b3a'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const org = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const request = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const member = {
  id: target,
  display_name: 'Kim Beispiel',
  role: 'lecturer' as const,
  active: true,
  confirmed: true,
  management_delegated: false,
  management_version: 2,
  can_set_management: true,
  can_set_active: true,
}
const registration: Registration = {
  role: 'client',
  organisation_id: org,
  email: 'test@example.invalid',
  display_name: 'Test',
  mode: 'invite',
}
function fixture(data: unknown) {
  const session = { user: { id: actor }, access_token: 'fixture' } as Session
  const invoke = vi.fn().mockResolvedValue({ data })
  const rpc = vi.fn().mockReturnValue({ setHeader: () => ({ abortSignal: async () => ({ data }) }) })
  const auth = vi.fn().mockResolvedValue({ data: { session } })
  const ctx: AdminContext = {
    client: { auth: { getSession: auth }, functions: { invoke }, rpc } as unknown as SupabaseClient,
    signal: new AbortController().signal,
    session,
    flags: { edition: 'customer-managed', academy: true, writable: true, lms: true },
    directory: {
      accounts: [member],
      organisations: [{ id: org, name: 'Beispiel', time_zone: 'Europe/Berlin' }],
      can_create_management: true,
      can_write: true,
    },
  }
  return { ctx, invoke, rpc, auth }
}
it('denies internal installations and scoped null directories', async () => {
  const { ctx, rpc } = fixture(null)
  await expect(readAcademyAdmin(ctx, null)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  await expect(readAcademyAdmin(ctx, ctx.flags)).rejects.toThrow('denied')
  expect(rpc).toHaveBeenCalledOnce()
})
it('checks the role, organisation, licence and operator before account creation', async () => {
  const { ctx, invoke, auth } = fixture(null)
  ctx.directory.can_create_management = false
  const create = (data: Registration) => createAcademyEntry(ctx, request, { kind: 'account', data })
  await expect(create({ ...registration, role: 'management', organisation_id: null })).rejects.toThrow(
    'denied',
  )
  await expect(create({ ...registration, organisation_id: actor })).rejects.toThrow('denied')
  ctx.flags!.writable = false
  await expect(create(registration)).rejects.toThrow('denied')
  ctx.flags!.writable = true
  auth.mockResolvedValueOnce({ data: { session: null } })
  await expect(create(registration)).rejects.toThrow('session_changed')
  expect(invoke).not.toHaveBeenCalled()
})
it('pins identical registration retries, strips any password on invitations and handles mail failure', async () => {
  const { ctx, invoke } = fixture({ status: 'created', user_id: target, access_email: 'failed' })
  invoke.mockResolvedValueOnce({ data: { status: 'in_progress' } })
  const create = () =>
    createAcademyEntry(ctx, request, { kind: 'account', data: { ...registration, password: 'ignored' } })
  await expect(create()).rejects.toThrow('in_progress')
  await expect(create()).resolves.toContain('Versand ist fehlgeschlagen')
  for (const [path, options] of invoke.mock.calls) {
    expect(path).toBe('accounts/v1/academy/users')
    expect(options.body).toEqual({ ...registration, idempotency_key: request })
    expect(options.headers.Authorization).toBe('Bearer fixture')
  }
  expect(creationError(new Error('academy_seat_limit'))).toContain('Kontoplätze')
})
it('pins management version and rejects stale or wrong-target confirmations', async () => {
  const { ctx, rpc } = fixture({ ...member, id: actor, management_delegated: true })
  await expect(changeAccount(ctx, target, 'management')).rejects.toThrow('unconfirmed')
  expect(rpc).toHaveBeenCalledWith('academy_set_management', {
    p_user_id: target,
    p_enabled: true,
    p_expected_version: 2,
  })
  ctx.directory.accounts = [{ ...member, can_set_management: false }]
  await expect(changeAccount(ctx, target, 'management')).rejects.toThrow('denied')
  expect(rpc).toHaveBeenCalledOnce()
})
it('preserves the final role and scopes additional grants to the reviewed revision', async () => {
  const role = { role: 'lecturer' as const, organisation_id: null, organisation_name: null }
  const grant = { role: 'participant' as const, organisation_id: org, organisation_name: 'Beispiel' }
  const grants: Grants = { roles: [role], revision: 'a'.repeat(32), can_write: true, can_grant: true }
  const { ctx, rpc } = fixture({ ...grants, roles: [role, grant], revision: 'b'.repeat(32) })
  await expect(changeGrant(ctx, target, grants, role, false)).rejects.toThrow('denied')
  await expect(changeGrant(ctx, target, grants, role, true)).rejects.toThrow('denied')
  await expect(changeGrant(ctx, target, { ...grants, can_grant: false }, grant, true)).rejects.toThrow(
    'denied',
  )
  await changeGrant(ctx, target, grants, grant, true)
  expect(rpc).toHaveBeenCalledOnce()
  expect(rpc).toHaveBeenCalledWith('academy_set_member_role', {
    p_user_id: target,
    p_role: grant.role,
    p_organisation_id: org,
    p_enabled: true,
    p_expected_revision: grants.revision,
  })
})
