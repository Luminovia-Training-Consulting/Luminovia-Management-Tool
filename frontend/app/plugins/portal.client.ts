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
    link,
  })
  const router = useRouter()
  const started = initialize()

  addRouteMiddleware(
    'portal-access',
    async (to) => {
      if (to.path === '/help') return
      await started
      if (to.path === '/login') {
        if (auth.authenticated.value) return navigateTo('/', { replace: true })
        return
      }
      if (!auth.authenticated.value) return navigateTo('/login', { replace: true })
    },
    { global: true },
  )

  const stop = watch([auth.ready, auth.authenticated], ([ready, allowed]) => {
    if (
      ready &&
      !allowed &&
      router.currentRoute.value.matched.length &&
      !['/login', '/help'].includes(router.currentRoute.value.path)
    ) {
      void router.replace('/login')
    }
  })
  const timer = window.setInterval(() => {
    if (auth.authenticated.value && document.visibilityState === 'visible') void auth.recheck()
  }, 30_000)
  function resume() {
    if (auth.authenticated.value && document.visibilityState === 'visible') void auth.recheck()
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
