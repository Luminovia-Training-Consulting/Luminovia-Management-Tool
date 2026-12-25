import { defineNuxtPlugin } from '#app'
import { registerPortalCacheClearHook } from '~/lib/query-client'

const PUSH_SUBSCRIPTION_CHANGED_MESSAGE = 'luminovia-push-subscription-changed'
const CLEAR_SHELL_CACHE_MESSAGE = 'luminovia-clear-shell-cache'
const PUSH_SUBSCRIPTION_CHANGED_EVENT = 'luminovia:push-subscription-changed'

function isAllowedOrigin(location: Location): boolean {
  return (
    location.protocol === 'https:' || location.hostname === '127.0.0.1' || location.hostname === 'localhost'
  )
}

/**
 * Register the portal shell Service Worker non-blockingly in production, relay
 * push-subscription rotation notices via a window event, and purge the shell
 * cache whenever portal queries are cleared (logout / user switch).
 */
export default defineNuxtPlugin(() => {
  if (typeof window === 'undefined' || !('serviceWorker' in navigator)) return
  const container = navigator.serviceWorker

  const onMessage = (event: MessageEvent) => {
    const data: unknown = event.data
    if (
      typeof data === 'object' &&
      data !== null &&
      (data as { type?: unknown }).type === PUSH_SUBSCRIPTION_CHANGED_MESSAGE
    ) {
      window.dispatchEvent(new CustomEvent(PUSH_SUBSCRIPTION_CHANGED_EVENT))
    }
  }

  container.addEventListener('message', onMessage)

  const unregisterCacheClear = registerPortalCacheClearHook(() => {
    try {
      container.controller?.postMessage({ type: CLEAR_SHELL_CACHE_MESSAGE })
    } catch {
      // Cache-clear notifications must never block logout or user switches.
    }
  })

  let onLoad: (() => void) | undefined
  if (import.meta.env.PROD && isAllowedOrigin(window.location)) {
    const register = () => {
      void container.register('/sw.js', { scope: '/' }).catch(() => {
        // Non-blocking PWA registration failures must not disrupt the portal shell.
      })
    }
    if (document.readyState === 'complete') {
      register()
    } else {
      onLoad = register
      window.addEventListener('load', onLoad, { once: true })
    }
  }

  if (import.meta.hot) {
    import.meta.hot.dispose(() => {
      if (onLoad) window.removeEventListener('load', onLoad)
      container.removeEventListener('message', onMessage)
      unregisterCacheClear()
    })
  }
})
