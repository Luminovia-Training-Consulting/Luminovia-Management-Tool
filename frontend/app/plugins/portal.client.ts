import { addRouteMiddleware, defineNuxtPlugin, navigateTo, useRouter, useRuntimeConfig } from '#app'
import { watch } from 'vue'
import { portalClient } from '~/lib/portal-client'
import { readPortalLink } from '~/lib/portal-setup'
import { createPortalAuth } from '~/lib/portal-auth'
import { clearPortalQueries, registerPortalCacheClearHook } from '~/lib/query-client'
import { setActivePortalSession } from '~/lib/scoped-rpc'

function safeReturnTo(raw: unknown): string {
  if (typeof raw !== 'string') return '/'
  const trimmed = raw.trim()
  if (
    !trimmed.startsWith('/') ||
    trimmed.startsWith('//') ||
    trimmed.includes('\\') ||
    /\p{Cc}/u.test(trimmed) ||
    trimmed === '/login' ||
    trimmed.startsWith('/login?') ||
    trimmed.startsWith('/login/') ||
    trimmed.startsWith('/login#')
  ) {
    return '/'
  }
  try {
    const resolved = new URL(trimmed, 'http://portal.local')
    if (
      resolved.origin !== 'http://portal.local' ||
      !resolved.pathname.startsWith('/') ||
      resolved.pathname.startsWith('//') ||
      resolved.pathname === '/login' ||
      resolved.pathname.startsWith('/login/') ||
      resolved.pathname === '/auth/callback' ||
      resolved.pathname.startsWith('/auth/callback/')
    ) {
      return '/'
    }
    return resolved.pathname + resolved.search + resolved.hash
  } catch {
    return '/'
  }
}

function loginRedirect(fullPath: string) {
  const target = safeReturnTo(fullPath)
  return target === '/' ? '/login' : { path: '/login', query: { returnTo: target } }
}

export default defineNuxtPlugin(() => {
  const config = useRuntimeConfig().public
  const link = readPortalLink(new URL(window.location.href))
  if (link) window.history.replaceState(window.history.state, '', '/login')
  const portal = portalClient(config.supabaseUrl, config.supabasePublishableKey)
  const { auth, initialize, dispose } = createPortalAuth(portal, {
    backend: config.supabaseUrl,
    key: config.supabasePublishableKey,
    supportInstallationId: ['customer-managed', 'customer-self-hosted'].includes(config.installationEdition)
      ? config.installationId
      : undefined,
    link,
  })
  const router = useRouter()
  const started = initialize()

  addRouteMiddleware(
    'portal-access',
    async (to) => {
      const toPath = to.path.replace(/\/$/, '') || '/'
      if (toPath === '/help') return
      await started
      if (toPath === '/support/access' && auth.supportSession.value) return
      if (toPath === '/login') {
        if (auth.authenticated.value) return navigateTo(safeReturnTo(to.query.returnTo), { replace: true })
        return
      }
      if (!auth.authenticated.value) return navigateTo(loginRedirect(to.fullPath), { replace: true })
    },
    { global: true },
  )

  const unregisterSessionClear = registerPortalCacheClearHook(() => {
    setActivePortalSession(null)
  })

  let lastUserId = auth.session.value?.user.id ?? ''
  let bootController: AbortController | undefined
  let cancelIdlePrefetch: (() => void) | undefined

  function cancelBootWork() {
    bootController?.abort()
    bootController = undefined
    cancelIdlePrefetch?.()
    cancelIdlePrefetch = undefined
  }

  const stopCacheGuard = watch(
    [auth.authenticated, () => auth.session.value],
    ([allowed, session]) => {
      const userId = session?.user.id ?? ''
      if (!allowed || (lastUserId && userId !== lastUserId)) {
        cancelBootWork()
        setActivePortalSession(null)
        clearPortalQueries()
      }
      setActivePortalSession(allowed ? session : null)
      const userChanged = allowed && Boolean(userId) && userId !== lastUserId
      lastUserId = allowed ? userId : ''
      if (userChanged && portal && session) {
        cancelBootWork()
        const controller = new AbortController()
        bootController = controller
        const knownPerms = auth.permissions.value
        void import('~/lib/portal-bootstrap')
          .then(({ bootstrapPortalSession, scheduleIdlePrefetch }) => {
            if (controller.signal.aborted || !portal) return null
            return bootstrapPortalSession(portal, session, knownPerms, controller.signal).then((seeded) => {
              if (controller.signal.aborted || !portal) return
              const permKey = (knownPerms.length ? knownPerms : (seeded?.permissions ?? [])).join(',')
              cancelIdlePrefetch = scheduleIdlePrefetch(portal, session, permKey, 200)
            })
          })
          .catch(() => {
            // Best-effort bootstrap prefetch must never disrupt navigation.
          })
      }
    },
    { immediate: true, flush: 'sync' },
  )

  const stop = watch([auth.ready, auth.authenticated, auth.supportSession], ([ready, allowed, support]) => {
    const currentPath = router.currentRoute.value.path.replace(/\/$/, '') || '/'
    if (
      ready &&
      !allowed &&
      !(support && currentPath === '/support/access') &&
      router.currentRoute.value.matched.length &&
      !['/login', '/help'].includes(currentPath)
    ) {
      void router.replace(loginRedirect(router.currentRoute.value.fullPath))
    }
  })
  let lastCheck = 0
  const timer = window.setInterval(resume, 120_000)
  function resume() {
    const now = Date.now()
    if (
      (auth.authenticated.value || auth.supportSession.value) &&
      document.visibilityState === 'visible' &&
      now - lastCheck >= 30_000
    ) {
      lastCheck = now
      void auth.recheck()
    }
  }
  document.addEventListener('visibilitychange', resume)
  if (import.meta.hot) {
    import.meta.hot.dispose(() => {
      cancelBootWork()
      unregisterSessionClear()
      stopCacheGuard()
      stop()
      setActivePortalSession(null)
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange', resume)
      dispose()
      portal?.auth.stopAutoRefresh()
    })
  }
  return { provide: { portal, portalAuth: auth } }
})
