import { useNuxtApp, useRuntimeConfig } from '#app'
import { effectScope, onScopeDispose, readonly, ref, shallowRef, watch } from 'vue'
import { usePortalAuth } from './usePortalAuth'
import { usePortal } from './usePortal'
import { readInstallation, type Installation } from '~/lib/installation'
import { withReadRetry } from '~/lib/read-retry'

function installationFailure(error: unknown): 'denied' | 'unavailable' {
  const code = error && typeof error === 'object' && 'code' in error ? error.code : null
  return code === '42501' || code === 'PT403' || code === 'PT401' ? 'denied' : 'unavailable'
}

function installationState() {
  const client = usePortal()
  const { session, authenticated } = usePortalAuth()
  const config = useRuntimeConfig().public
  const capabilities = shallowRef<Installation | null>(null)
  const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
  const retry = ref(0)
  let activeUserId = ''
  watch(
    [() => session.value?.user.id, authenticated, retry],
    ([userId, isAuthenticated], _, cleanup) => {
      const actor = session.value
      if (!client || !isAuthenticated || !actor || !userId) {
        activeUserId = ''
        capabilities.value = null
        state.value = 'denied'
        return
      }
      const sameUser = capabilities.value !== null && activeUserId === userId
      if (!sameUser) {
        capabilities.value = null
        state.value = 'loading'
      }
      activeUserId = userId
      const controller = new AbortController()
      const { signal } = controller
      let timer: ReturnType<typeof setTimeout> | undefined
      const refresh = async () => {
        try {
          if (!navigator.onLine) throw new Error('offline')
          const flags = await withReadRetry(
            () => {
              const current = session.value
              if (!current || current.user.id !== userId) throw new Error('denied')
              return readInstallation({ client, session: current, signal }, config)
            },
            { signal },
          )
          if (signal.aborted) return
          capabilities.value = flags
          state.value = 'ready'
        } catch (error) {
          if (signal.aborted) return
          const failure =
            error instanceof Error && error.message === 'denied' ? 'denied' : installationFailure(error)
          if (failure === 'denied') {
            capabilities.value = null
            state.value = 'denied'
          } else if (capabilities.value === null) {
            state.value = failure
          }
        }
        if (config.installationEdition !== 'internal' && !signal.aborted) timer = setTimeout(refresh, 10000)
      }
      const reset = () => {
        retry.value++
      }
      if (config.installationEdition !== 'internal') {
        window.addEventListener('offline', reset)
        window.addEventListener('online', reset)
      }
      cleanup(() => {
        controller.abort()
        clearTimeout(timer)
        window.removeEventListener('offline', reset)
        window.removeEventListener('online', reset)
      })
      void refresh()
    },
    { immediate: true, flush: 'sync' },
  )
  return { capabilities: readonly(capabilities), state: readonly(state), refresh: () => retry.value++ }
}
type Runtime = { refs: number; value: ReturnType<typeof installationState>; stop: () => void }
const instances = new WeakMap<object, Runtime>()
/** Share one actor-bound verification across the shell, pages and nested course panels. */
export function useInstallation() {
  const app = useNuxtApp()
  let instance = instances.get(app)
  if (!instance) {
    const scope = effectScope(true)
    const value = scope.run(installationState)!
    instance = { refs: 0, value, stop: () => scope.stop() }
    instances.set(app, instance)
  }
  const shared = instance
  shared.refs++
  onScopeDispose(() => {
    if (--shared.refs === 0) {
      shared.stop()
      instances.delete(app)
    }
  })
  return shared.value
}
