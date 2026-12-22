import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useInstallation } from './useInstallation'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import { sessionRequest } from '~/lib/order-request'
import type { ScopedRpc } from '~/lib/scoped-rpc'

// A page gets a new immutable request function on account, permission, edition or
// network changes. Never cache private data across the lifetime of that function.
export function useScopedRpc(allowed: () => boolean = () => true, includeAcademy = false) {
  const client = usePortal()
  const { session, authenticated, permissions } = usePortalAuth()
  const { capabilities } = useInstallation()
  const online = ref(navigator.onLine)
  const revision = ref(0)
  const change = () => {
    online.value = navigator.onLine
  }
  window.addEventListener('online', change)
  window.addEventListener('offline', change)
  onScopeDispose(() => {
    window.removeEventListener('online', change)
    window.removeEventListener('offline', change)
  })
  const request = shallowRef<ScopedRpc>()
  watch(
    [
      allowed,
      authenticated,
      () => session.value?.user.id,
      () => permissions.value.join(','),
      () => capabilities.value?.edition,
      online,
      revision,
    ],
    ([can, active], _, cleanup) => {
      const actorId = session.value?.user.id
      const flags = capabilities.value
      if (
        !can ||
        !active ||
        !client ||
        !actorId ||
        !flags ||
        (!includeAcademy && flags.academy) ||
        !online.value
      ) {
        request.value = undefined
        return
      }
      const run = new AbortController()
      cleanup(() => run.abort())
      request.value = (method, ...args) => {
        const current = session.value
        if (!authenticated.value || !current || current.user.id !== actorId)
          return Promise.reject(new Error('session_changed'))
        return sessionRequest(
          client,
          current,
          method,
          (args[0] ?? {}) as import('~/lib/order-request').SessionRpcArgs<typeof method>,
          run.signal,
        )
      }
    },
    { immediate: true, flush: 'sync' },
  )
  return { request, online, refresh: () => revision.value++ }
}
