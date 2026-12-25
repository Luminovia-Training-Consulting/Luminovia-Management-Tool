import { computed, shallowRef } from 'vue'
import { FunctionsHttpError, type Session, type SupabaseClient } from '@supabase/supabase-js'

import {
  enrollAuthenticator,
  savePortalPassword,
  validPassword,
  type PortalLink,
  assertCurrent,
} from './portal-setup'
import { synchronizePushActor } from '../../shared/settings/push-browser'
import { clearPortalQueries } from './query-client'
import { abortSignalTimeout } from './abort-signal'

const unavailable = 'Die Anmeldung ist gerade nicht verfügbar. Bitte versuche es erneut.'
const transientWarning = 'Die Sitzung wird vorübergehend nicht neu bestätigt. Bitte prüfe deine Verbindung.'
const noConfig = 'Die Verbindung zum Portal ist nicht konfiguriert.'
const noAccess = 'Für dieses Konto ist kein Portalzugriff freigeschaltet.'
const sessionExpired = 'Deine Sitzung ist abgelaufen. Bitte melde dich erneut an.'
const validEmail = (email: string) => email.length <= 254 && /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)
const invalidLink = 'Dieser Link ist ungültig oder abgelaufen. Fordere einen neuen Link an.'

function rpcStatus(result: unknown): number | undefined {
  if (!result || typeof result !== 'object') return undefined
  if ('status' in result && typeof result.status === 'number') return result.status
  if ('error' in result && result.error && typeof result.error === 'object' && 'status' in result.error) {
    const status = (result.error as { status?: unknown }).status
    if (typeof status === 'number') return status
  }
  return undefined
}

function isExpiredTokenError(reason: unknown, status?: number): boolean {
  const code = reason && typeof reason === 'object' && 'code' in reason ? String(reason.code ?? '') : ''
  const httpStatus = status ?? rpcStatus(reason)
  return httpStatus === 401 || code === 'PT401' || code === 'PGRST301'
}

function isAccessDeniedError(reason: unknown, status?: number): boolean {
  const code = reason && typeof reason === 'object' && 'code' in reason ? String(reason.code ?? '') : ''
  const httpStatus = status ?? rpcStatus(reason)
  return httpStatus === 403 || code === '42501' || code === 'PT403'
}

function isExplicitAuthDenial(reason: unknown, status?: number): boolean {
  return isExpiredTokenError(reason, status) || isAccessDeniedError(reason, status)
}

type Factor = { id: string; label: string }
export type PortalAuth = ReturnType<typeof createPortalAuth>['auth']

/** One instance per client app. Never put access or refresh tokens in Nuxt payloads. */
export function createPortalAuth(
  client: SupabaseClient | null,
  options?: { backend: string; key: string; link: PortalLink | null; supportInstallationId?: string },
) {
  let link = options?.link ?? null
  const linkType = shallowRef(link?.type)
  const passwordRequired = shallowRef(false)
  const enrollmentRequired = shallowRef(false)
  const enrollment = shallowRef<Awaited<ReturnType<typeof enrollAuthenticator>> | null>(null)
  const notice = shallowRef('')
  let resetActor: string | null = null
  const session = shallowRef<Session | null>(null)
  // A diagnostic-only identity must never become a portal session or receive portal grants.
  const supportSession = shallowRef<Session | null>(null)
  const permissions = shallowRef<readonly string[]>([])
  const factors = shallowRef<readonly Factor[]>([])
  const error = shallowRef(!client ? noConfig : link?.type === 'invalid' ? invalidLink : '')
  const ready = shallowRef(!client)
  const busy = shallowRef(false)
  const connected = shallowRef(false)
  let current: Session | null = null
  let revision = 0
  let pending = Promise.resolve()
  let disposed = false
  let suppressNextSignedOut = false
  let unsubscribe: (() => void) | undefined

  function clearAccess() {
    clearPortalQueries()
    session.value = null
    supportSession.value = null
    permissions.value = []
    factors.value = []
    enrollment.value = null
    enrollmentRequired.value = false
    passwordRequired.value = false
  }

  async function expireSession(version: number) {
    if (!client || version !== revision || disposed) return
    current = null
    connected.value = false
    clearAccess()
    notice.value = ''
    error.value = sessionExpired
    suppressNextSignedOut = true
    try {
      await client.auth.signOut({ scope: 'local' })
    } catch {
      // Local state is already cleared; keep the user signed out in the UI.
    } finally {
      suppressNextSignedOut = false
    }
  }

  async function tryRefreshSession(expected: Session, version: number): Promise<Session | null> {
    if (!client || version !== revision || disposed) return null
    const refreshFn = (
      client.auth as {
        refreshSession?: () => Promise<{ data?: { session?: Session | null }; error?: unknown }>
      }
    ).refreshSession
    if (typeof refreshFn !== 'function') return null
    try {
      const refreshed = await refreshFn.call(client.auth)
      if (version !== revision || disposed) return null
      const fresh = refreshed.data?.session
      if (
        refreshed.error ||
        !fresh ||
        fresh.user.id !== expected.user.id ||
        !fresh.access_token ||
        fresh.access_token === expected.access_token
      ) {
        return null
      }
      return fresh
    } catch {
      return null
    }
  }

  async function check(next: Session | null, refresh = false, yieldLock = false, tokenRetried = false) {
    if (!client || disposed) return
    const version = ++revision
    if (next?.user.id !== current?.user.id) clearPortalQueries()
    if (!next || next.user.id !== resetActor) resetActor = null
    current = next
    void synchronizePushActor(next?.user.id ?? null)
    connected.value = !!next
    if (!refresh) {
      clearAccess()
      ready.value = !next
      error.value = ''
      notice.value = ''
    }
    if (!next) return
    try {
      // Supabase auth callbacks must release their lock before another Auth call.
      if (yieldLock) await new Promise((resolve) => setTimeout(resolve, 0))
      if (version !== revision) return
      const rpcWithTimeout = async <T>(call: PromiseLike<T>): Promise<T> => {
        let timer: ReturnType<typeof setTimeout> | undefined
        try {
          return await Promise.race([
            Promise.resolve(call),
            new Promise<never>((_, reject) => {
              timer = setTimeout(() => reject(new DOMException('Request timed out', 'TimeoutError')), 15_000)
            }),
          ])
        } finally {
          if (timer) clearTimeout(timer)
        }
      }
      const result = await rpcWithTimeout(client.rpc('portal_access'))
      if (version !== revision) return
      const status = rpcStatus(result)
      const code = result.error?.code
      if (isExpiredTokenError(result.error, status)) {
        if (!tokenRetried) {
          const fresh = await tryRefreshSession(next, version)
          if (version !== revision || disposed) return
          if (fresh) {
            await check(fresh, refresh, false, true)
            return
          }
        }
        await expireSession(version)
        return
      }
      const denied = isAccessDeniedError(result.error, status) || (!result.error && result.data === false)
      const installationId = options?.supportInstallationId
      if ((denied && !installationId) || (!result.error && result.data !== true && !denied)) {
        clearAccess()
        notice.value = ''
        error.value = noAccess
        return
      }
      if (!denied && result.error && code !== 'PT412' && code !== 'PT428') {
        throw Object.assign(result.error instanceof Error ? result.error : new Error('portal_access'), {
          code,
          status,
        })
      }
      const mfa = client.auth.mfa
      const canReadPermissions =
        !denied && code !== 'PT412' && code !== 'PT428' && resetActor !== next.user.id
      const [assuranceResult, accessResult] = await Promise.allSettled([
        rpcWithTimeout(mfa.getAuthenticatorAssuranceLevel()),
        canReadPermissions ? rpcWithTimeout(client.rpc('get_my_permissions')) : Promise.resolve(null),
      ])
      if (version !== revision) return
      if (assuranceResult.status === 'rejected') throw assuranceResult.reason
      const assurance = assuranceResult.value
      if (assurance.error || !assurance.data.currentLevel) {
        throw assurance.error
          ? Object.assign(new Error('assurance'), {
              code: (assurance.error as { code?: string }).code,
              status: rpcStatus(assurance.error),
            })
          : new Error('assurance')
      }
      if (
        code === 'PT412' ||
        (assurance.data.nextLevel === 'aal2' && assurance.data.currentLevel !== 'aal2')
      ) {
        clearAccess()
        const devices = await rpcWithTimeout(mfa.listFactors())
        if (version !== revision) return
        if (devices.error) {
          throw Object.assign(new Error('factors'), {
            code: (devices.error as { code?: string }).code,
            status: rpcStatus(devices.error),
          })
        }
        factors.value = devices.data.totp
          .filter((f) => f.status === 'verified')
          .map((f, index) => ({
            id: f.id,
            label: f.friendly_name || 'Authenticator ' + (index + 1),
          }))
        enrollmentRequired.value = !factors.value.length
        notice.value = ''
        error.value = ''
        return
      }
      if (code === 'PT428' || resetActor === next.user.id) {
        clearAccess()
        passwordRequired.value = true
        notice.value = ''
        error.value = ''
        return
      }
      if (denied) {
        if (!installationId) throw Object.assign(new Error('denied'), { status: 403 })
        const { supportAccess } = await import('./academy-access')
        if (version !== revision) return
        const result = await supportAccess(
          {
            client,
            session: next,
            signal: abortSignalTimeout(15000),
            roles: [],
            permissions: [],
            zone: 'UTC',
            academy: { installationId, writable: false },
          },
          { p_action: 'list' },
        )
        if (version !== revision) return
        if (result.action !== 'list' || (!result.can_read && !result.can_manage)) {
          clearAccess()
          notice.value = ''
          error.value = noAccess
          return
        }
        if (!supportSession.value) clearAccess()
        supportSession.value = next
        if (notice.value === transientWarning) notice.value = ''
        error.value = ''
        return
      }
      if (accessResult.status === 'rejected') throw accessResult.reason
      const access = accessResult.value
      if (!access) throw new Error('permissions')
      if (access.error) {
        if (isExpiredTokenError(access.error, rpcStatus(access))) {
          if (!tokenRetried) {
            const fresh = await tryRefreshSession(next, version)
            if (version !== revision || disposed) return
            if (fresh) {
              await check(fresh, refresh, false, true)
              return
            }
          }
          await expireSession(version)
          return
        }
        throw Object.assign(new Error('permissions'), {
          code: access.error.code,
          status: rpcStatus(access),
        })
      }
      if (!Array.isArray(access.data) || !access.data.every((v) => typeof v === 'string'))
        throw new Error('permissions')
      // Avoid re-running every permission-bound query when a background
      // session check confirms the same grants in a different order.
      const grants = new Set<string>(access.data)
      if (grants.size !== permissions.value.length || permissions.value.some((grant) => !grants.has(grant))) {
        permissions.value = [...grants]
      }
      session.value = next
      supportSession.value = null
      if (notice.value === transientWarning) notice.value = ''
      error.value = ''
    } catch (reason) {
      if (version === revision) {
        if (isExpiredTokenError(reason)) {
          if (!tokenRetried) {
            const fresh = await tryRefreshSession(next, version)
            if (version !== revision || disposed) return
            if (fresh) {
              await check(fresh, refresh, false, true)
              return
            }
          }
          await expireSession(version)
          return
        }
        const explicitDenial = isExplicitAuthDenial(reason)
        if (refresh && (session.value || supportSession.value) && !explicitDenial) {
          notice.value = transientWarning
          error.value = ''
        } else {
          clearAccess()
          notice.value = ''
          error.value = explicitDenial ? noAccess : unavailable
        }
      }
    } finally {
      if (version === revision) ready.value = true
    }
  }

  function publish(next: Session | null, refresh = false, yieldLock = false) {
    pending = check(next, refresh, yieldLock)
    return pending
  }

  async function initialize() {
    if (!client || unsubscribe || disposed) return
    const start = revision
    const { data } = client.auth.onAuthStateChange((event, next) => {
      if (disposed || link || event === 'INITIAL_SESSION') return
      if (event === 'SIGNED_OUT' && suppressNextSignedOut) {
        suppressNextSignedOut = false
        return
      }
      if (event === 'PASSWORD_RECOVERY') resetActor = next?.user.id ?? null
      if (event === 'SIGNED_IN' && current?.access_token === next?.access_token && next) return
      const refresh =
        event === 'TOKEN_REFRESHED' &&
        !!next &&
        current?.user.id === next.user.id &&
        (!!session.value || !!supportSession.value)
      void publish(event === 'SIGNED_OUT' ? null : next, refresh, true)
    })
    unsubscribe = () => data.subscription.unsubscribe()
    if (link) {
      ready.value = true
      return
    }
    try {
      const result = await client.auth.getSession()
      if (revision !== start) return pending
      if (result.error) throw result.error
      await publish(result.data.session)
    } catch {
      if (revision === start && !disposed) {
        ready.value = true
        error.value = unavailable
      }
    }
  }

  async function signIn(identifier: string, password: string) {
    if (!client || busy.value || !ready.value || current || link || disposed) return
    const email = identifier.trim()
    if (!validEmail(email) || !password) {
      error.value = 'Gib deine E-Mail-Adresse und dein Passwort ein.'
      return
    }
    const start = revision
    busy.value = true
    error.value = ''
    try {
      const { data, error: failure } = await client.functions.invoke('human-login', {
        body: { identifier: email, password },
      })
      if (start !== revision) return
      if (failure instanceof FunctionsHttpError) {
        const status = failure.context.status
        if (status === 429) {
          error.value = 'Zu viele Anmeldeversuche. Bitte warte einen Moment.'
          return
        }
        if (status === 400 || status === 401) {
          error.value = 'E-Mail-Adresse oder Passwort ist falsch.'
          return
        }
      }
      if (
        failure ||
        typeof data?.access_token !== 'string' ||
        !data.access_token ||
        typeof data?.refresh_token !== 'string' ||
        !data.refresh_token
      )
        throw new Error('exchange')
      const installed = await client.auth.setSession({
        access_token: data.access_token,
        refresh_token: data.refresh_token,
      })
      if (installed.error || !installed.data.session) throw new Error('session')
      await (start === revision ? publish(installed.data.session) : pending)
    } catch {
      if (start === revision) error.value = unavailable
    } finally {
      busy.value = false
    }
  }

  async function requestReset(identifier: string) {
    if (!client || busy.value || current || link || disposed) return
    const email = identifier.trim()
    notice.value = ''
    error.value = ''
    if (!validEmail(email)) {
      error.value = 'Gib eine gültige E-Mail-Adresse ein.'
      return
    }
    busy.value = true
    try {
      const result = await client.auth.resetPasswordForEmail(email, {
        redirectTo: window.location.origin + '/auth/callback',
      })
      if (result.error) throw result.error
      notice.value =
        'Wenn ein Konto zu dieser Adresse existiert, erhältst du einen einmaligen Link. Er ist 24 Stunden gültig. Öffne ihn in diesem Browser.'
    } catch {
      error.value = unavailable
    } finally {
      busy.value = false
    }
  }

  function dismissLink() {
    if (busy.value) return
    link = null
    linkType.value = undefined
    error.value = ''
  }

  async function acceptLink() {
    if (!client || busy.value || !link || link.type === 'invalid' || disposed) return
    busy.value = true
    try {
      const result =
        link.type === 'pkce'
          ? await client.auth.exchangeCodeForSession(link.token)
          : await client.auth.verifyOtp({ type: link.type, token_hash: link.token })
      if (result.error || !result.data.session || disposed) throw new Error('invalid_link')
      link = null
      linkType.value = undefined
      resetActor = result.data.session.user.id
      await publish(result.data.session)
    } catch {
      link = { type: 'invalid' }
      linkType.value = 'invalid'
      error.value = invalidLink
    } finally {
      busy.value = false
    }
  }

  async function startEnrollment() {
    if (!client || !current || busy.value || !enrollmentRequired.value || disposed) return
    const start = revision
    busy.value = true
    error.value = ''
    try {
      const device = await enrollAuthenticator(client, current)
      if (revision !== start) return
      enrollment.value = device
      factors.value = [{ id: device.id, label: 'Authenticator' }]
      enrollmentRequired.value = false
    } catch {
      if (revision === start) error.value = 'Die Einrichtung ist fehlgeschlagen. Prüfe deinen Zugriff erneut.'
    } finally {
      busy.value = false
    }
  }

  async function setPassword(password: string) {
    if (!client || !current || busy.value || !passwordRequired.value || disposed) return
    if (!validPassword(password)) {
      error.value = 'Bitte beachte die Anforderungen an dein neues Passwort.'
      return
    }
    const start = revision
    busy.value = true
    error.value = ''
    try {
      if (!options) throw new Error('configuration')
      await savePortalPassword(client, current, options.backend, options.key, password)
      if (revision !== start) return
      resetActor = null
      await publish(current)
      if (passwordRequired.value) error.value = 'Passwort gespeichert. Prüfe den Zugriff erneut.'
    } catch {
      if (revision === start)
        error.value = 'Der Passwortwechsel konnte nicht bestätigt werden. Bitte versuche es erneut.'
    } finally {
      busy.value = false
    }
  }

  async function verify(factorId: string, code: string) {
    if (!client || busy.value || !current || !factors.value.some((f) => f.id === factorId) || disposed) return
    await challenge(factorId, code)
  }

  async function verifyOptional(expected: Session, factorId: string, code: string) {
    if (!client || !session.value || !current || busy.value || disposed) throw new Error('session')
    await assertCurrent(client, expected)
    if (!session.value || session.value.access_token !== expected.access_token || busy.value || disposed)
      throw new Error('session')
    const result = await challenge(factorId, code)
    if (!result || session.value?.user.id !== expected.user.id) throw new Error('challenge')
  }

  async function challenge(factorId: string, code: string) {
    if (!client) return false
    const start = revision
    busy.value = true
    error.value = ''
    try {
      if (!/^\d{6}$/.test(code)) throw new Error('code')
      const result = await client.auth.mfa.challengeAndVerify({ factorId, code })
      if (result.error) throw result.error
      if (revision === start) {
        const refreshed = await client.auth.getSession()
        if (refreshed.error || !refreshed.data.session) throw new Error('session')
        if (revision === start) await publish(refreshed.data.session)
      }
      await pending
      return true
    } catch {
      if (start === revision)
        error.value = 'Der Sicherheitscode konnte nicht bestätigt werden. Bitte versuche es erneut.'
      return false
    } finally {
      busy.value = false
    }
  }

  async function signOut() {
    if (!client || busy.value || disposed) return
    const start = revision
    busy.value = true
    try {
      const result = await client.auth.signOut({ scope: 'local' })
      if (result.error) throw result.error
      if (revision === start) await publish(null)
    } catch {
      if (revision === start) error.value = 'Die Abmeldung ist fehlgeschlagen. Bitte versuche es erneut.'
    } finally {
      busy.value = false
    }
  }

  let checking: Promise<void> | undefined
  function recheck() {
    if (checking && checking === pending) return checking
    if (current && !busy.value && ready.value && !disposed) {
      pending = check(current, !!session.value || !!supportSession.value)
      const request = pending
      checking = request
      void request.finally(() => {
        if (checking === request) checking = undefined
      })
    }
    return pending
  }

  function dispose() {
    disposed = true
    revision++
    unsubscribe?.()
    current = null
    clearAccess()
  }

  const auth = {
    session: computed(() => session.value),
    supportSession: computed(() => supportSession.value),
    authenticated: computed(() => !!session.value),
    permissions: computed(() => permissions.value),
    ready: computed(() => ready.value),
    busy: computed(() => busy.value),
    connected: computed(() => connected.value),
    factors: computed(() => factors.value),
    error: computed(() => error.value),
    linkType: computed(() => linkType.value),
    enrollment: computed(() => enrollment.value),
    enrollmentRequired: computed(() => enrollmentRequired.value),
    passwordRequired: computed(() => passwordRequired.value),
    notice: computed(() => notice.value),
    signIn,
    signOut,
    verify,
    verifyOptional,
    recheck,
    startEnrollment,
    setPassword,
    acceptLink,
    dismissLink,
    requestReset,
  }
  return { auth, initialize, dispose }
}
