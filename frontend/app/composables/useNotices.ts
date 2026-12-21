import { useNuxtApp } from '#app'
import { ref, watch, onScopeDispose, shallowRef } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import { useInstallation } from './useInstallation'
import { sessionRequest } from '~/lib/order-request'
import { noticeDenied, type NoticeRequest } from '~/lib/announcements'

export function useNotices(admin = false) {
  const client = usePortal(),
    { session, authenticated, permissions } = usePortalAuth(),
    { capabilities } = useInstallation()
  const online = ref(navigator.onLine)
  const change = () => {
    online.value = navigator.onLine
  }
  window.addEventListener('online', change)
  window.addEventListener('offline', change)
  onScopeDispose(() => {
    window.removeEventListener('online', change)
    window.removeEventListener('offline', change)
  })
  const request = shallowRef<NoticeRequest>()
  const allowed = ref(false)
  const retry = ref(0)
  watch(
    [
      () => session.value?.user.id,
      authenticated,
      () => JSON.stringify(permissions.value),
      online,
      () => capabilities.value?.edition,
      retry,
    ],
    (_, __, cleanup) => {
      const actorId = session.value?.user.id
      const permitted = permissions.value.includes('announcements.manage')
      allowed.value = permitted
      request.value = undefined
      if (
        !actorId ||
        !authenticated.value ||
        !client ||
        !online.value ||
        capabilities.value?.edition !== 'internal' ||
        (admin && !permitted)
      )
        return
      const ctrl = new AbortController()
      cleanup(() => ctrl.abort())
      request.value = (name, args) => {
        const current = session.value
        if (!authenticated.value || !current || current.user.id !== actorId)
          return Promise.reject(new Error('session_changed'))
        return sessionRequest(client, current, name, args, ctrl.signal)
      }
    },
    { immediate: true, flush: 'sync' },
  )
  const failed = (error: unknown) => {
    if (noticeDenied(error)) {
      request.value = undefined
      return true
    }
    return false
  }
  return { request, online, allowed, failed, retry }
}
// Keep only the invalidation counter in Nuxt. Scoped response data lives in the mounted banner.
const revisions = new WeakMap<object, import('vue').Ref<number>>()
export function useNoticeRevision() {
  const app = useNuxtApp()
  const current = revisions.get(app) ?? ref(0)
  revisions.set(app, current)
  return current
}
