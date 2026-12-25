import { afterEach, describe, expect, it, vi } from 'vitest'
import { FunctionsHttpError, type Session, type SupabaseClient } from '@supabase/supabase-js'
import { createPortalAuth } from '../app/lib/portal-auth'
import { enrollAuthenticator, readPortalLink, validPassword, type PortalLink } from '../app/lib/portal-setup'
import { portalClient } from '../app/lib/portal-client'

const account = { user: { id: 'alice' }, access_token: 'access', refresh_token: 'refresh' } as Session
const ok = (data: unknown) => ({ data, error: null })
const denied = (code: string) => ({ data: null, error: { code } })

afterEach(() => vi.unstubAllGlobals())

function fixture(initial: Session | null = null, link: PortalLink | null = null) {
  let event: (name: string, value: Session | null) => void = () => {}
  const unsubscribe = vi.fn()
  const auth = {
    exchangeCodeForSession: vi.fn(async () => ok({ session: account })),
    verifyOtp: vi.fn(async () => ok({ session: account })),
    resetPasswordForEmail: vi.fn(async () => ok({})),
    getSession: vi.fn(async () => ok({ session: initial })),
    onAuthStateChange: vi.fn((callback: typeof event) => {
      event = callback
      return { data: { subscription: { unsubscribe } } }
    }),
    setSession: vi.fn(async () => {
      event('SIGNED_IN', account)
      return ok({ session: account })
    }),
    signOut: vi.fn(async () => {
      event('SIGNED_OUT', null)
      return ok(null)
    }),
    mfa: {
      getAuthenticatorAssuranceLevel: vi.fn(async () => ok({ currentLevel: 'aal1', nextLevel: 'aal1' })),
      enroll: vi.fn(async () =>
        ok({ id: 'new', totp: { secret: 'example', qr_code: 'data:image/svg+xml,...' } }),
      ),
      unenroll: vi.fn(async () => ok({})),
      listFactors: vi.fn(async () => ok({ totp: [{ id: 'device', status: 'verified' }] })),
      challengeAndVerify: vi.fn(async () => {
        event('MFA_CHALLENGE_VERIFIED', { ...account, access_token: 'upgraded' })
        return ok({})
      }),
    },
  }
  const invoke = vi.fn(async (): Promise<{ data: unknown; error: unknown }> => ok(account))
  const rpc = vi.fn(async (name: string): Promise<{ data: unknown; error: unknown; status?: number }> =>
    ok(name === 'portal_access' ? true : ['courses.read']),
  )
  const state = createPortalAuth({ auth, functions: { invoke }, rpc } as unknown as SupabaseClient, {
    backend: 'https://example.invalid/backend',
    key: 'sb_publishable_test',
    link,
  })
  return {
    ...state,
    api: auth,
    invoke,
    rpc,
    unsubscribe,
    event: (name: string, value: Session | null) => event(name, value),
  }
}

describe('portal authentication', () => {
  it('only publishes a separate support identity after a successful scoped list and drops revoked access', async () => {
    const installationId = '62a54f84-d612-4b2c-a19b-4acd5577d93f'
    const { api } = fixture(account)
    let active = true
    const rpc = vi.fn((key: string) =>
      key === 'portal_access'
        ? Promise.resolve(denied('42501'))
        : {
            setHeader: vi.fn().mockReturnThis(),
            abortSignal: async () =>
              ok({
                action: 'list',
                installation_id: installationId,
                can_read: active,
                can_manage: false,
                can_issue: false,
                grants: [],
              }),
          },
    )
    const { auth, initialize } = createPortalAuth({ auth: api, rpc } as unknown as SupabaseClient, {
      backend: 'https://example.invalid',
      key: 'test',
      link: null,
      supportInstallationId: installationId,
    })
    await initialize()
    expect(auth.authenticated.value).toBe(false)
    expect(auth.permissions.value).toEqual([])
    expect(auth.session.value).toBeNull()
    expect(auth.supportSession.value?.user.id).toBe(account.user.id)
    active = false
    await auth.recheck()
    expect(auth.supportSession.value).toBeNull()
    expect(rpc.mock.calls.map(([key]) => key)).not.toContain('get_my_permissions')
  })
  it('pins optional MFA to the initiating account and publishes its upgraded session', async () => {
    const { auth, initialize, api } = fixture(account)
    await initialize()
    await expect(
      auth.verifyOptional({ ...account, access_token: 'changed' }, 'device', '123456'),
    ).rejects.toThrow()
    expect(api.mfa.challengeAndVerify).not.toHaveBeenCalled()
    await auth.verifyOptional(account, 'device', '123456')
    expect(auth.session.value?.access_token).toBe('upgraded')
  })
  it('coalesces overlapping background checks and keeps unchanged grants stable', async () => {
    const { auth, initialize, rpc } = fixture(account)
    await initialize()
    const initial = auth.permissions.value
    rpc.mockClear()
    await Promise.all([auth.recheck(), auth.recheck()])
    expect(rpc.mock.calls).toEqual([['portal_access'], ['get_my_permissions']])
    expect(auth.permissions.value).toBe(initial)
    rpc.mockResolvedValueOnce(ok(true)).mockResolvedValueOnce(ok(['jobs.manage', 'courses.read']))
    await auth.recheck()
    const changed = auth.permissions.value
    expect(changed).not.toBe(initial)
    rpc.mockResolvedValueOnce(ok(true)).mockResolvedValueOnce(ok(['courses.read', 'jobs.manage']))
    await auth.recheck()
    expect(auth.permissions.value).toBe(changed)
    await auth.recheck()
    expect(auth.permissions.value).toEqual(['courses.read'])
  })
  it('only exchanges a human login and admits an actor after the native access check', async () => {
    const { initialize, auth, api, rpc, invoke } = fixture()
    await initialize()
    expect(auth.authenticated.value).toBe(false)
    await auth.signIn('  alice@example.invalid ', 'short')
    expect(invoke).toHaveBeenCalledWith('human-login', {
      body: { identifier: 'alice@example.invalid', password: 'short' },
    })
    expect(api.setSession).toHaveBeenCalledWith({ access_token: 'access', refresh_token: 'refresh' })
    expect(rpc.mock.calls).toEqual([['portal_access'], ['get_my_permissions']])
    expect(auth.permissions.value).toEqual(['courses.read'])
    expect(auth.session.value?.user.id).toBe('alice')
    await auth.signOut()
    expect(api.signOut).toHaveBeenCalledWith({ scope: 'local' })
    expect(auth.session.value).toBeNull()
    expect(auth.permissions.value).toEqual([])
  })

  it.each(['PT428', '42501', 'PT503'])('blocks access on %s without exposing tokens', async (code) => {
    const { initialize, auth, rpc } = fixture(account)
    rpc.mockResolvedValueOnce(denied(code))
    await initialize()
    expect(auth.authenticated.value).toBe(false)
    expect(auth.connected.value).toBe(true)
    expect(auth.error.value).not.toContain(account.access_token)
    expect(rpc).toHaveBeenCalledTimes(1)
  })

  it('requires an enrolled verified device, then rechecks the server after challenge', async () => {
    const { initialize, auth, rpc, api } = fixture(account)
    rpc.mockResolvedValueOnce(denied('PT412'))
    await initialize()
    expect(auth.factors.value[0]?.id).toBe('device')
    expect(auth.session.value).toBeNull()
    await auth.verify('other', '123456')
    await auth.verify('device', 'abc')
    expect(api.mfa.challengeAndVerify).not.toHaveBeenCalled()
    api.mfa.getAuthenticatorAssuranceLevel.mockResolvedValueOnce(
      ok({ currentLevel: 'aal2', nextLevel: 'aal2' }),
    )
    await auth.verify('device', '123456')
    expect(api.mfa.challengeAndVerify).toHaveBeenCalledWith({ factorId: 'device', code: '123456' })
    expect(rpc.mock.calls).toEqual([['portal_access'], ['portal_access'], ['get_my_permissions']])
    expect(auth.session.value?.access_token).toBe('upgraded')
  })

  it('never promotes a session requiring enrollment or higher assurance', async () => {
    const { initialize, auth, api } = fixture(account)
    api.mfa.getAuthenticatorAssuranceLevel.mockResolvedValueOnce(
      ok({ currentLevel: 'aal1', nextLevel: 'aal2' }),
    )
    api.mfa.listFactors.mockResolvedValueOnce(ok({ totp: [{ id: 'x', status: 'unverified' }] }))
    await initialize()
    expect(auth.session.value).toBeNull()
    expect(auth.factors.value).toEqual([])
    expect(auth.enrollmentRequired.value).toBe(true)
  })

  it('does not restore access after sign-out when a delayed permission lookup returns', async () => {
    const { auth, initialize, rpc, event, dispose, unsubscribe } = fixture(account)
    const result = Promise.withResolvers<ReturnType<typeof ok>>()
    rpc.mockResolvedValueOnce(ok(true)).mockReturnValueOnce(result.promise)
    const started = initialize()
    await vi.waitFor(() => expect(rpc).toHaveBeenCalledTimes(2))
    event('SIGNED_OUT', null)
    result.resolve(ok(['courses.read']))
    await started
    expect(auth.session.value).toBeNull()
    expect(auth.permissions.value).toEqual([])
    dispose()
    expect(unsubscribe).toHaveBeenCalledOnce()
  })

  it('rejects invalid credentials locally and does not show server response details', async () => {
    const { auth, initialize, invoke, api } = fixture()
    await initialize()
    await auth.signIn('missing-email', 'private')
    expect(invoke).not.toHaveBeenCalled()
    invoke.mockResolvedValueOnce({
      data: null,
      error: new FunctionsHttpError(new Response('private', { status: 429 })),
    })
    await auth.signIn('alice@example.invalid', 'private')
    expect(auth.error.value).toMatch(/Zu viele/)
    expect(auth.error.value).not.toContain('private')
    expect(api.setSession).not.toHaveBeenCalled()
  })

  it('removes previously visible permissions when portal access is lost', async () => {
    const { auth, initialize, rpc } = fixture(account)
    await initialize()
    expect(auth.authenticated.value).toBe(true)
    rpc.mockResolvedValueOnce(ok(false))
    await auth.recheck()
    expect(auth.authenticated.value).toBe(false)
    expect(auth.permissions.value).toEqual([])
  })

  it.each([
    { data: null, error: { code: 'PT503' }, status: 503 },
    { data: null, error: { code: 'PGRST000' }, status: 502 },
    { data: null, error: { code: '57014' }, status: 408 },
    new TypeError('Failed to fetch'),
  ])('preserves active session on transient recheck failure (%#)', async (failure) => {
    const { auth, initialize, rpc } = fixture(account)
    await initialize()
    const perms = auth.permissions.value
    if (failure instanceof Error) rpc.mockRejectedValueOnce(failure)
    else rpc.mockResolvedValueOnce(failure)
    await auth.recheck()
    expect(auth.authenticated.value).toBe(true)
    expect(auth.session.value?.user.id).toBe('alice')
    expect(auth.permissions.value).toBe(perms)
    expect(auth.error.value).toBe('')
    expect(auth.notice.value).toMatch(/vorübergehend|Verbindung/)
    rpc.mockResolvedValueOnce(ok(true)).mockResolvedValueOnce(ok(['courses.read']))
    await auth.recheck()
    expect(auth.authenticated.value).toBe(true)
    expect(auth.notice.value).toBe('')
  })

  it.each([
    { data: null, error: { code: '42501' }, status: 403 },
    { data: null, error: { code: 'PT401' }, status: 401 },
    { data: null, error: { message: 'Forbidden' }, status: 403 },
  ])('clears active session on explicit denial during recheck (%#)', async (denial) => {
    const { auth, initialize, rpc } = fixture(account)
    await initialize()
    rpc.mockResolvedValueOnce(denial)
    await auth.recheck()
    expect(auth.authenticated.value).toBe(false)
    expect(auth.session.value).toBeNull()
    expect(auth.permissions.value).toEqual([])
  })

  it('refreshes without wiping session or permissions on TOKEN_REFRESHED', async () => {
    const { auth, initialize, rpc, event } = fixture(account)
    await initialize()
    const initialPermissions = auth.permissions.value
    const rotated = { ...account, access_token: 'rotated-access' } as Session
    const gate = Promise.withResolvers<{ data: unknown; error: unknown; status?: number }>()
    rpc.mockReturnValueOnce(gate.promise)
    event('TOKEN_REFRESHED', rotated)
    await vi.waitFor(() => expect(rpc).toHaveBeenCalledTimes(3))
    expect(auth.authenticated.value).toBe(true)
    expect(auth.permissions.value).toBe(initialPermissions)
    gate.resolve({ data: null, error: { code: 'PT503' }, status: 503 })
    await new Promise((resolve) => setTimeout(resolve, 10))
    expect(auth.authenticated.value).toBe(true)
    expect(auth.permissions.value).toBe(initialPermissions)
    expect(auth.notice.value).toMatch(/vorübergehend|Verbindung/)
    rpc.mockResolvedValueOnce(ok(true)).mockResolvedValueOnce(ok(['courses.read']))
    await auth.recheck()
    expect(auth.session.value?.access_token).toBe('rotated-access')
    expect(auth.notice.value).toBe('')
  })

  it('fails closed without configuration and rejects insecure remote URLs and privileged keys', async () => {
    expect(portalClient('http://example.invalid/backend', 'sb_publishable_test')).toBeNull()
    expect(portalClient('https://example.invalid/backend', 'private')).toBeNull()
    expect(
      portalClient(
        'https://example.invalid/backend',
        'header.' + btoa(JSON.stringify({ role: 'service_role' })) + '.signature',
      ),
    ).toBeNull()
    const { auth, initialize } = createPortalAuth(null)
    await initialize()
    expect(auth.ready.value).toBe(true)
    expect(auth.authenticated.value).toBe(false)
    expect(auth.error.value).toMatch(/konfiguriert/)
  })
})

describe('recovery and initial setup', () => {
  const opaque = 'x'.repeat(48)
  const callback = 'https://example.invalid/auth/callback?'
  it('uses the fixed callback and keeps the response neutral', async () => {
    vi.stubGlobal('window', { location: { origin: 'https://example.invalid' } })
    const { auth, initialize, api } = fixture()
    await initialize()
    await auth.requestReset(' test@example.invalid ')
    expect(api.resetPasswordForEmail).toHaveBeenCalledWith('test@example.invalid', {
      redirectTo: 'https://example.invalid/auth/callback',
    })
    expect(auth.notice.value).toMatch(/Wenn ein Konto/)
    expect(auth.notice.value).not.toContain('test@example.invalid')
  })

  it('does not trust an ambiguous link or silently reuse another browser session', async () => {
    for (const input of [
      'error=expired',
      'code=' + opaque + '&code=' + opaque,
      'code=' + opaque + '#access_token=invalid',
      'token_hash=' + opaque + '&type=magiclink',
    ]) {
      const link = readPortalLink(new URL(callback + input))
      expect(link?.type).toBe('invalid')
      const { auth, initialize, api } = fixture(account, link)
      await initialize()
      await auth.acceptLink()
      expect(auth.session.value).toBeNull()
      expect(api.verifyOtp).not.toHaveBeenCalled()
      expect(api.getSession).not.toHaveBeenCalled()
    }
  })

  it.each(['invite', 'recovery', 'pkce'])(
    'keeps %s private until confirmation and requires a new password',
    async (type) => {
      const params = type === 'pkce' ? 'code=' + opaque : 'token_hash=' + opaque + '&type=' + type
      const { auth, initialize, api, rpc } = fixture(account, readPortalLink(new URL(callback + params)))
      await initialize()
      expect(api.verifyOtp).not.toHaveBeenCalled()
      expect(api.exchangeCodeForSession).not.toHaveBeenCalled()
      await auth.acceptLink()
      if (type === 'pkce') expect(api.exchangeCodeForSession).toHaveBeenCalledWith(opaque)
      else expect(api.verifyOtp).toHaveBeenCalledWith({ type, token_hash: opaque })
      expect(auth.linkType.value).toBeUndefined()
      expect(auth.passwordRequired.value).toBe(true)
      expect(auth.session.value).toBeNull()
      expect(rpc.mock.calls).toEqual([['portal_access']])
      await auth.acceptLink()
      expect(api.exchangeCodeForSession.mock.calls.length + api.verifyOtp.mock.calls.length).toBe(1)
    },
  )

  it('requires the existing second factor before a recovery password change', async () => {
    const { auth, initialize, api } = fixture(account, { type: 'recovery', token: opaque })
    api.mfa.getAuthenticatorAssuranceLevel.mockResolvedValueOnce(
      ok({ currentLevel: 'aal1', nextLevel: 'aal2' }),
    )
    await initialize()
    await auth.acceptLink()
    expect(auth.passwordRequired.value).toBe(false)
    expect(auth.factors.value).toHaveLength(1)
    api.mfa.getAuthenticatorAssuranceLevel.mockResolvedValueOnce(
      ok({ currentLevel: 'aal2', nextLevel: 'aal2' }),
    )
    await auth.verify('device', '123456')
    expect(auth.passwordRequired.value).toBe(true)
    expect(auth.session.value).toBeNull()
  })

  it('confirms password receipt on the same actor and rechecks portal access', async () => {
    const { auth, initialize, rpc } = fixture(account)
    rpc.mockResolvedValueOnce(denied('PT428'))
    const send = vi.fn(async () => Response.json({ id: 'alice' }))
    vi.stubGlobal('fetch', send)
    await initialize()
    expect(auth.passwordRequired.value).toBe(true)
    expect(validPassword('abcdefgh')).toBe(false)
    await auth.setPassword('short')
    expect(send).not.toHaveBeenCalled()
    await auth.setPassword('Example1!')
    expect(send).toHaveBeenCalledWith(
      'https://example.invalid/backend/auth/v1/user',
      expect.objectContaining({ method: 'PUT', redirect: 'error', cache: 'no-store', credentials: 'omit' }),
    )
    expect(auth.authenticated.value).toBe(true)
    expect(rpc.mock.calls).toEqual([['portal_access'], ['portal_access'], ['get_my_permissions']])
  })

  it('refuses to write after a session change', async () => {
    const { auth, initialize, rpc, api } = fixture(account)
    rpc.mockResolvedValueOnce(denied('PT428'))
    const send = vi.fn()
    vi.stubGlobal('fetch', send)
    await initialize()
    api.getSession.mockResolvedValueOnce(ok({ session: { ...account, access_token: 'other' } }))
    await auth.setPassword('Example1!')
    expect(send).not.toHaveBeenCalled()
    expect(auth.session.value).toBeNull()
  })

  it('enrolls a TOTP factor and clears the pairing secret on logout', async () => {
    const { auth, initialize, rpc, api } = fixture(account)
    rpc.mockResolvedValueOnce(denied('PT412'))
    api.mfa.listFactors.mockResolvedValue(
      ok({
        totp: [],
        all: [
          { id: 'ours', status: 'unverified', factor_type: 'totp', friendly_name: 'Portal authenticator' },
          { id: 'other', status: 'unverified', factor_type: 'totp', friendly_name: 'Other' },
        ],
      }),
    )
    await initialize()
    await auth.startEnrollment()
    expect(api.mfa.unenroll.mock.calls).toEqual([[{ factorId: 'ours' }]])
    expect(auth.enrollment.value?.id).toBe('new')
    expect(auth.session.value).toBeNull()
    await auth.signOut()
    expect(auth.enrollment.value).toBeNull()
  })

  it('rejects additional verified TOTP enrollment by default and generates unique friendly names when allowAdditional is set', async () => {
    const { api } = fixture(account)
    api.mfa.listFactors.mockResolvedValue(
      ok({
        totp: [
          { id: 'v1', status: 'verified', factor_type: 'totp', friendly_name: 'Portal authenticator' },
          { id: 'v2', status: 'verified', factor_type: 'totp', friendly_name: 'Portal authenticator 2' },
        ],
        all: [
          { id: 'v1', status: 'verified', factor_type: 'totp', friendly_name: 'Portal authenticator' },
          { id: 'v2', status: 'verified', factor_type: 'totp', friendly_name: 'Portal authenticator 2' },
          { id: 'u3', status: 'unverified', factor_type: 'totp', friendly_name: 'Portal authenticator 3' },
          { id: 'u-other', status: 'unverified', factor_type: 'totp', friendly_name: 'Other device' },
        ],
      }),
    )
    const client = { auth: api } as unknown as SupabaseClient
    await expect(enrollAuthenticator(client, account)).rejects.toThrow('factor_changed')
    expect(api.mfa.enroll).not.toHaveBeenCalled()

    const setup = await enrollAuthenticator(client, account, { allowAdditional: true })
    expect(setup.id).toBe('new')
    expect(api.mfa.unenroll.mock.calls).toEqual([[{ factorId: 'u3' }]])
    expect(api.mfa.enroll).toHaveBeenCalledWith({
      factorType: 'totp',
      issuer: 'Luminovia',
      friendlyName: 'Portal authenticator 3',
    })
  })
})

describe('expired token (401) vs denied access (403)', () => {
  it('refreshes once on 401 and recovers when a fresh session is returned', async () => {
    const refreshed = { ...account, access_token: 'refreshed-access' } as Session
    const { auth, initialize, api, rpc } = fixture(account)
    const refreshSession = vi.fn(async () => ok({ session: refreshed }))
    Object.assign(api, { refreshSession })
    rpc
      .mockResolvedValueOnce({ data: null, error: { code: 'PGRST301' }, status: 401 })
      .mockResolvedValueOnce(ok(true))
      .mockResolvedValueOnce(ok(['courses.read']))
    await initialize()
    expect(refreshSession).toHaveBeenCalledOnce()
    expect(auth.authenticated.value).toBe(true)
    expect(auth.session.value?.access_token).toBe('refreshed-access')
    expect(auth.error.value).toBe('')
  })

  it('signs out locally and clears connected when 401 cannot be refreshed', async () => {
    const { auth, initialize, api, rpc } = fixture(account)
    const refreshSession = vi.fn(async () => ({ data: { session: null }, error: new Error('expired') }))
    Object.assign(api, { refreshSession })
    rpc.mockResolvedValueOnce({ data: null, error: { code: 'PT401' }, status: 401 })
    await initialize()
    expect(refreshSession).toHaveBeenCalledOnce()
    expect(api.signOut).toHaveBeenCalledWith({ scope: 'local' })
    expect(auth.connected.value).toBe(false)
    expect(auth.authenticated.value).toBe(false)
    expect(auth.error.value).toMatch(/abgelaufen/)
  })

  it('keeps genuine 403 as noAccess without attempting token refresh', async () => {
    const { auth, initialize, api, rpc } = fixture(account)
    const refreshSession = vi.fn(async () => ok({ session: account }))
    Object.assign(api, { refreshSession })
    rpc.mockResolvedValueOnce({ data: null, error: { code: '42501' }, status: 403 })
    await initialize()
    expect(refreshSession).not.toHaveBeenCalled()
    expect(api.signOut).not.toHaveBeenCalled()
    expect(auth.connected.value).toBe(true)
    expect(auth.authenticated.value).toBe(false)
    expect(auth.error.value).toMatch(/kein Portalzugriff/)
  })
})
