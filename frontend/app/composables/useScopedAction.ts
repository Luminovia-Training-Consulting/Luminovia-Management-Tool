import { shallowRef, watch, ref } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import type { ScopedRpc, RequestContext } from '~/lib/scoped-rpc'
import { sessionRequest } from '~/lib/order-request'
import { accessDenied } from '~/lib/scoped-rpc'
import { retries } from '~/lib/request-key'
export function useScopedAction<T>(
  scope: () => string | undefined,
  load: (request: ScopedRpc, ctx: RequestContext) => Promise<T>,
) {
  const client = usePortal()
  const { authenticated, session, permissions } = usePortalAuth()
  const busy = ref(false),
    retry = ref(0),
    error = ref(''),
    state = ref<'denied' | 'unavailable' | 'loading'>('loading')
  const data = shallowRef<T>()
  let request: ScopedRpc | undefined,
    key = retries()
  watch(
    [
      scope,
      authenticated,
      () => session.value?.user.id,
      () => session.value?.access_token,
      () => JSON.stringify(permissions.value),
      retry,
    ],
    async ([target], _, cleanup) => {
      const actor = session.value
      busy.value = false
      error.value = ''
      state.value = 'loading'
      data.value = undefined
      request = undefined
      key = retries()
      if (!target) return
      if (!actor || !authenticated.value || !client) {
        state.value = 'denied'
        return
      }
      const controller = new AbortController()
      const { signal } = controller
      cleanup(() => controller.abort())
      request = (route, ...args) =>
        sessionRequest(
          client,
          actor,
          route,
          (args[0] ?? {}) as import('~/lib/order-request').SessionRpcArgs<typeof route>,
          signal,
        )
      try {
        const value = await load(request, { client, session: actor, signal, permissions: permissions.value })
        if (!signal.aborted) data.value = value
      } catch (reason) {
        if (!signal.aborted) state.value = accessDenied(reason) ? 'denied' : 'unavailable'
      }
    },
    { immediate: true, flush: 'sync' },
  )
  async function run<R>(
    operation: (request: ScopedRpc, current: T, key: ReturnType<typeof retries>) => Promise<R>,
    done: (result: R) => void,
  ) {
    const rpc = request,
      current = data.value
    if (!rpc || busy.value || current === undefined) return
    busy.value = true
    error.value = ''
    try {
      const result = await operation(rpc, current, key)
      if (request === rpc) {
        key = retries()
        done(result)
      }
    } catch (reason) {
      if (request !== rpc) return
      if (accessDenied(reason)) {
        data.value = undefined
        state.value = 'denied'
        request = undefined
        busy.value = false
      } else error.value = 'Aktion nicht bestätigt. Bitte Eingaben und aktuellen Stand prüfen.'
    } finally {
      if (request === rpc) busy.value = false
    }
  }
  return { busy, retry, error, state, data, run }
}
