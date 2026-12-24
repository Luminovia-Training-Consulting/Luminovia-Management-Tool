import { addRouteMiddleware, defineNuxtPlugin, navigateTo, useRouter, useRuntimeConfig } from '#app'
import { watch } from 'vue'
import { portalClient } from '~/lib/portal-client'
import { readPortalLink } from '~/lib/portal-setup'
import { createPortalAuth } from '~/lib/portal-auth'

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
        if (auth.authenticated.value) return navigateTo('/', { replace: true })
        return
      }
      if (!auth.authenticated.value) return navigateTo('/login', { replace: true })
    },
    { global: true },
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
      void router.replace('/login')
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
      stop()
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange', resume)
      dispose()
      portal?.auth.stopAutoRefresh()
    })
  }
  return { provide: { portal, portalAuth: auth } }
})
