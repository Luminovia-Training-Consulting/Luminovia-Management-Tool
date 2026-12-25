// @vitest-environment happy-dom
import { mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import PeoplePagination from '../app/components/molecules/PeoplePagination.vue'
import PeopleRow from '../app/components/molecules/PeopleRow.vue'
import PeopleDirectoryHeader from '../app/components/organisms/PeopleDirectoryHeader.vue'
import {
  canResend,
  computeAccountFilterCounts,
  hydrateAccounts,
  matchesAccountFilters,
  readAccounts,
  readAllAccounts,
  readPeople,
  resendSetup,
  type AccountFilters,
  type Person,
} from '../app/lib/people-directory'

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
  setup_pending: true,
  email: 'lecturer@example.invalid',
}
function fixture() {
  const signal = new AbortController().signal
  const rpc = vi.fn(() => ({
    setHeader: vi.fn(),
    abortSignal: async () => ({ data: [person], error: null }),
  }))
  const invoke = vi.fn<(path: string, options?: unknown) => Promise<{ data: unknown; error: unknown }>>(
    async () => ({
      data: { items: [target] },
      error: null,
    }),
  )
  const resetPasswordForEmail = vi.fn(async () => ({ error: null }))
  const getSession = vi.fn(async () => ({ data: { session }, error: null }))
  const client = {
    rpc,
    functions: { invoke },
    auth: { getSession, resetPasswordForEmail },
  } as unknown as SupabaseClient
  return { client, rpc, invoke, resetPasswordForEmail, getSession, signal }
}

const routerLinkStub = {
  props: ['to'],
  template: "<a :href=\"typeof to === 'string' ? to : ''\"><slot /></a>",
}

const originalLocation = window.location
beforeEach(() => {
  Object.defineProperty(window, 'location', {
    configurable: true,
    value: { ...originalLocation, origin: 'https://example.invalid' },
  })
})
afterEach(() => {
  Object.defineProperty(window, 'location', {
    configurable: true,
    value: originalLocation,
  })
  vi.unstubAllGlobals()
})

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
it('forwards topicFilter when resending setup from the topic-filtered people directory', async () => {
  const topicId = '11111111-1111-4111-8111-111111111111'
  const { client, rpc, signal, resetPasswordForEmail } = fixture()
  expect(await resendSetup(client, session, grants, person, 'Beispiel', signal, topicId)).toBe('requested')
  expect(rpc).toHaveBeenCalledWith('people_directory', {
    p_search: 'Beispiel',
    p_label: '',
    p_topic_id: topicId,
  })
  expect(resetPasswordForEmail).toHaveBeenCalledOnce()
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
  expect(page.rows[0]?.account?.setup_pending).toBe(true)
  expect(invoke.mock.calls[0]?.[0]).toContain('&offset=25')
  expect(
    await resendSetup(client, session, ['users.roles.manage', 'users.manage'], page.rows[0]!, '', signal),
  ).toBe('requested')
  expect(resetPasswordForEmail).toHaveBeenCalledOnce()
})
it('hydrates batched readAllAccounts rows so filtered resend never triggers WeakMap changed error', async () => {
  const { client, invoke, signal, resetPasswordForEmail } = fixture()
  const second = {
    ...target,
    id: '22222222-2222-4222-8222-222222222222',
    display_name: 'Zweite Person',
    email: 'second@example.invalid',
    roles: ['client'],
    setup_pending: true,
  }
  invoke
    .mockResolvedValueOnce({ data: { items: [target], total: 2, limit: 1, offset: 0 }, error: null })
    .mockResolvedValueOnce({ data: { items: [second], total: 2, limit: 1, offset: 1 }, error: null })
    .mockResolvedValueOnce({ data: { items: [second] }, error: null })
    .mockResolvedValueOnce({
      data: { items: [{ ...second, email: 'changed@example.invalid' }] },
      error: null,
    })

  const batched = await readAllAccounts(client, session, '', signal)
  expect(batched.capped).toBe(false)
  expect(batched.total).toBe(2)
  expect(batched.rows[1]?.account?.setup_pending).toBe(true)
  expect(await resendSetup(client, session, grants, batched.rows[1]!, '', signal)).toBe('requested')
  expect(await resendSetup(client, session, grants, batched.rows[1]!, '', signal)).toBe('changed')
  expect(resetPasswordForEmail).toHaveBeenCalledOnce()
})
it('caps readAllAccounts scans cleanly and preserves WeakMap hydration via hydrateAccounts', async () => {
  const { client, invoke, signal } = fixture()
  const second = { ...target, id: '33333333-3333-4333-8333-333333333333', email: 'third@example.invalid' }
  invoke.mockResolvedValueOnce({
    data: { items: [target, second], total: 5, limit: 2, offset: 0 },
    error: null,
  })
  const batched = await readAllAccounts(client, session, '', signal, { cap: 1 })
  expect(batched.capped).toBe(true)
  expect(batched.total).toBe(5)
  expect(batched.rows).toHaveLength(1)

  const hydrated = await hydrateAccounts([{ ...target, email: 'invalid-email' }])
  expect(hydrated[0]?.account?.can_resend_setup).toBe(false)
})
it('computes exact cross-filtered counts so Gesperrt (N) always matches all N rows', () => {
  const rows: Person[] = [
    {
      ...person,
      id: '10000000-0000-4000-8000-000000000001',
      account: { ...target, id: '10000000-0000-4000-8000-000000000001', active: true, roles: ['lecturer'] },
    },
    {
      ...person,
      id: '10000000-0000-4000-8000-000000000002',
      account: {
        ...target,
        id: '10000000-0000-4000-8000-000000000002',
        active: false,
        roles: ['lecturer'],
        invite_status: 'failed',
      },
    },
    {
      ...person,
      id: '10000000-0000-4000-8000-000000000003',
      account: {
        ...target,
        id: '10000000-0000-4000-8000-000000000003',
        active: false,
        roles: ['client'],
        email_confirmed_at: '2026-12-01T10:00:00Z',
      },
    },
  ]

  const allFilters: AccountFilters = { status: 'all', role: '', confirmation: 'all' }
  const allCounts = computeAccountFilterCounts(rows, allFilters)
  expect(allCounts).toMatchObject({ active: 1, blocked: 2, confirmed: 1, pending: 1, failed: 1, total: 3 })
  expect(rows.filter((row) => matchesAccountFilters(row, { ...allFilters, status: 'blocked' }))).toHaveLength(
    allCounts.blocked,
  )

  const roleCounts = computeAccountFilterCounts(rows, {
    status: 'blocked',
    role: 'lecturer',
    confirmation: 'all',
  })
  expect(roleCounts).toMatchObject({ active: 1, blocked: 1, confirmed: 0, pending: 0, failed: 1, total: 1 })
  expect(
    rows.filter((row) =>
      matchesAccountFilters(row, { status: 'blocked', role: 'lecturer', confirmation: 'all' }),
    ),
  ).toHaveLength(roleCounts.blocked)
})
it('renders 0 Konten in PeopleDirectoryHeader, uses nav in PeoplePagination, and preserves recovery controls in PeopleRow', async () => {
  const header = mount(PeopleDirectoryHeader, {
    global: { stubs: { NuxtLink: routerLinkStub } },
    props: {
      search: '',
      accounts: true,
      feedback: false,
      loading: false,
      failure: false,
      offset: 0,
      rowCount: 0,
      total: 0,
      peopleLimit: 200,
      filterActive: true,
      allLoaded: true,
      blocked: false,
      activeCount: 1,
      blockedCount: 0,
      canManage: true,
      canInvite: true,
      showMailCheck: false,
      showCompanyLink: false,
      inspect: false,
      hasReadiness: false,
    },
  })
  expect(header.get('[role="status"]').text()).toBe('0 Konten')
  expect(header.text()).toContain('Aktiv (1)')
  header.unmount()

  const pagination = mount(PeoplePagination, {
    props: { offset: 0, rowCount: 25, total: 40, accountLimit: 25, disabled: false },
  })
  expect(pagination.get('nav').attributes('aria-label')).toBe('Seitennavigation')
  expect(pagination.text()).toContain('1–25 von 40')
  pagination.unmount()

  const row = mount(PeopleRow, {
    global: { stubs: { RouterLink: routerLinkStub } },
    props: {
      person: {
        ...person,
        account: { ...target, active: true, setup_pending: true, can_change_active: true },
      },
      inspect: false,
      allowed: true,
      busy: false,
      blocked: false,
      details: false,
      expanded: false,
      activation: true,
      activationError: 'Kontodaten geändert. Bitte aktualisiere die Liste.',
    },
  })
  expect(row.text()).toContain('Aktiv')
  expect(row.text()).toContain('Einrichtung offen')
  expect(row.findAll('button').some((btn) => btn.text().trim() === 'Konto deaktivieren')).toBe(true)
  const refreshBtn = row.findAll('button').find((btn) => btn.text().trim() === 'Liste aktualisieren')
  expect(refreshBtn).toBeDefined()
  await refreshBtn!.trigger('click')
  expect(row.emitted('refresh')).toEqual([[]])
  row.unmount()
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
