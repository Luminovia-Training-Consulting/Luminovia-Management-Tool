import { useNuxtApp, useRuntimeConfig } from '#app'
import { effectScope, onScopeDispose, readonly, ref, shallowRef, watch } from 'vue'
import { usePortalAuth } from './usePortalAuth'
import { usePortal } from './usePortal'
import { readInstallation, type Installation } from '~/lib/installation'
import { courseFailure } from '~/lib/course-library'
function installationState() {
  const client = usePortal()
  const { session, authenticated } = usePortalAuth()
  const config = useRuntimeConfig().public
  const capabilities = shallowRef<Installation | null>(null)
  const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
  const retry = ref(0)
  watch(
    [() => session.value?.access_token, authenticated, retry],
    (_, __, cleanup) => {
      capabilities.value = null
      state.value = 'loading'
      const actor = session.value
      if (!client || !authenticated.value || !actor) {
        state.value = 'denied'
        return
      }
      const controller = new AbortController()
      const { signal } = controller
      let timer: ReturnType<typeof setTimeout> | undefined
      const refresh = async () => {
        try {
          if (!navigator.onLine) throw new Error('offline')
          const flags = await readInstallation({ client, session: actor, signal }, config)
          if (signal.aborted) return
          capabilities.value = flags
          state.value = 'ready'
        } catch (error) {
          if (signal.aborted) return
          capabilities.value = null
          state.value = error instanceof Error && error.message === 'denied' ? 'denied' : courseFailure(error)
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
