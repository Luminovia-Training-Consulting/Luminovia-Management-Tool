import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { canResend, readAccounts, readPeople, resendSetup, type Person } from '../app/lib/people-directory'

const user = { id: '788a33d4-fa60-4de7-b902-c09912c55174' }
const session = { user, access_token: 'audited-session' } as Session
const grants = ['contracts.read', 'users.manage', 'users.roles.manage']
const person: Person = {
  id: '6006d809-9ef7-4535-af30-6f29750641ee',
  display_name: 'Beispiel',
  luminovia_user_id: null,
  bio_de: null,
  bio_en: null,
  country: '',
  readiness: { confirmed_after_invite: false, setup: false, booking: 'setup' },
}
const target = {
  id: person.id,
  display_name: person.display_name,
  luminovia_user_id: null,
  active: true,
  roles: ['lecturer'],
  can_assign_roles: true,
  can_resend_setup: true,
  email: 'lecturer@example.invalid',
}
function fixture() {
  const signal = new AbortController().signal
  const rpc = vi.fn(() => ({
    setHeader: vi.fn(),
    abortSignal: async () => ({ data: [person], error: null }),
  }))
  const invoke = vi.fn(async (): Promise<{ data: unknown; error: unknown }> => ({
    data: { items: [target] },
    error: null,
  }))
  const resetPasswordForEmail = vi.fn(async () => ({ error: null }))
  const getSession = vi.fn(async () => ({ data: { session }, error: null }))
  const client = {
    rpc,
    functions: { invoke },
    auth: { getSession, resetPasswordForEmail },
  } as unknown as SupabaseClient
  return { client, rpc, invoke, resetPasswordForEmail, getSession, signal }
}

beforeEach(() => vi.stubGlobal('window', { location: { origin: 'https://example.invalid' } }))
afterEach(() => vi.unstubAllGlobals())

it('loads the real directory contract without generating a request for each recipient', async () => {
  const { client, rpc, invoke, signal, resetPasswordForEmail } = fixture()
  expect(await readPeople(client, ' Beispiel ', signal)).toEqual([person])
  expect(rpc).toHaveBeenCalledWith('people_directory', {
    p_search: 'Beispiel',
    p_label: '',
    p_topic_id: null,
  })
  expect(invoke).not.toHaveBeenCalled()
  expect(resetPasswordForEmail).not.toHaveBeenCalled()
})
it('refreshes eligibility and sends a setup link to the exact authorized account on demand', async () => {
  const { client, invoke, signal, resetPasswordForEmail } = fixture()
  const result = await resendSetup(client, session, grants, person, '', signal)
  expect(result).toBe('requested')
  expect(invoke).toHaveBeenCalledWith(
    'accounts/v1/users?q=' + person.id + '&limit=1&offset=0',
    expect.objectContaining({ method: 'GET', signal }),
  )
  expect(resetPasswordForEmail).toHaveBeenCalledExactlyOnceWith(target.email, {
    redirectTo: 'https://example.invalid/auth/callback?setup=1',
  })
})
it.each([
  { id: user.id },
  { active: false },
  { roles: ['admin'] },
  { roles: ['client'] },
  { can_assign_roles: false },
  { can_resend_setup: false },
  { can_resend_setup: undefined },
  { email: '' },
])('never sends when the authorized account no longer matches %o', async (patch) => {
  const { client, invoke, signal, resetPasswordForEmail } = fixture()
  invoke.mockResolvedValueOnce({ data: { items: [{ ...target, ...patch }] }, error: null })
  expect(await resendSetup(client, session, grants, person, '', signal)).toBe('denied')
  expect(resetPasswordForEmail).not.toHaveBeenCalled()
})
it('hides the action without authority, invitation evidence, or a pending setup', () => {
  expect(canResend(person, user.id, ['users.manage'])).toBe(false)
  expect(canResend(person, person.id, grants)).toBe(false)
  expect(canResend({ ...person, readiness: undefined }, user.id, grants)).toBe(false)
  expect(
    canResend(
      { ...person, readiness: { setup: true, confirmed_after_invite: true, booking: 'ready' } },
      user.id,
      grants,
    ),
  ).toBe(false)
  expect(
    canResend(
      { ...person, readiness: { setup: false, confirmed_after_invite: null, booking: 'setup' } },
      user.id,
      grants,
    ),
  ).toBe(false)
})
it('refuses to proceed after a session change or cancellation', async () => {
  const { client, getSession, signal, resetPasswordForEmail } = fixture()
  getSession
    .mockResolvedValueOnce({ data: { session }, error: null })
    .mockResolvedValueOnce({ data: { session: { ...session, access_token: 'changed' } }, error: null })
  expect(await resendSetup(client, session, grants, person, '', signal)).toBe('unavailable')
  expect(await resendSetup(client, session, grants, person, '', AbortSignal.abort())).toBe('unavailable')
  expect(resetPasswordForEmail).not.toHaveBeenCalled()
})
it('reads additional account pages retaining email metadata and supports company setup', async () => {
  const { client, invoke, signal, resetPasswordForEmail } = fixture()
  const company = { ...target, roles: ['client'] }
  invoke
    .mockResolvedValueOnce({ data: { items: [company], total: 26, limit: 25, offset: 25 }, error: null })
    .mockResolvedValueOnce({ data: { items: [company] }, error: null })
  const page = await readAccounts(client, session, '', 25, signal)
  expect(page.total).toBe(26)
  expect(page.rows[0]?.account?.email).toBe(target.email)
  expect(invoke.mock.calls[0]?.[0]).toContain('&offset=25')
  expect(
    await resendSetup(client, session, ['users.roles.manage', 'users.manage'], page.rows[0]!, '', signal),
  ).toBe('requested')
  expect(resetPasswordForEmail).toHaveBeenCalledOnce()
})
it('allows management setup only with a fresh server grant and an unchanged recipient', async () => {
  const { client, invoke, signal, resetPasswordForEmail } = fixture()
  const manager = { ...target, roles: ['management'] }
  invoke.mockResolvedValueOnce({ data: { items: [manager], limit: 25, offset: 0, total: 1 }, error: null })
  const { rows } = await readAccounts(client, session, '', 0, signal)
  expect(canResend(rows[0]!, user.id, grants)).toBe(true)
  for (const [patch, expected] of [
    [{ can_resend_setup: false }, 'denied'],
    [{ email: 'other@example.invalid' }, 'changed'],
    [{ roles: ['client'] }, 'changed'],
    [{}, 'requested'],
  ] as const) {
    invoke.mockResolvedValueOnce({ data: { items: [{ ...manager, ...patch }] }, error: null })
    expect(await resendSetup(client, session, grants, rows[0]!, '', signal)).toBe(expected)
  }
  expect(resetPasswordForEmail).toHaveBeenCalledOnce()
})
