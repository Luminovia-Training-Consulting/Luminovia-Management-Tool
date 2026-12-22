import { useNuxtApp } from '#app'
import { computed, effectScope, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import { sessionRequest } from '~/lib/order-request'

const roleListSchema = z.array(z.string())

function createSessionRolesState() {
  const client = usePortal()
  const { authenticated, session } = usePortalAuth()
  const roles = shallowRef<readonly string[]>([])
  const loaded = ref(false)
  const sources = shallowRef<readonly (() => boolean)[]>([])
  const shouldFetch = computed(() => sources.value.some((fn) => fn()))
  const cache = new Map<string, readonly string[]>()
  const inflight = new Map<string, Promise<readonly string[]>>()
  let activeUser = ''

  function register(enabled: () => boolean) {
    sources.value = [...sources.value, enabled]
    return () => {
      sources.value = sources.value.filter((item) => item !== enabled)
    }
  }

  watch(
    [authenticated, () => session.value?.user.id, () => session.value?.access_token, shouldFetch],
    ([isAuthenticated, userId, , needed], _, cleanup) => {
      if (!isAuthenticated || !client || !session.value || !userId) {
        activeUser = ''
        cache.clear()
        inflight.clear()
        roles.value = []
        loaded.value = false
        return
      }
      if (activeUser && activeUser !== userId) {
        cache.clear()
        inflight.clear()
      }
      activeUser = userId
      const cached = cache.get(userId)
      if (cached) {
        roles.value = cached
        loaded.value = true
        return
      }
      if (!needed) {
        roles.value = []
        loaded.value = false
        return
      }
      roles.value = []
      loaded.value = false
      const controller = new AbortController()
      cleanup(() => controller.abort())
      const currentSession = session.value
      let pending = inflight.get(userId)
      if (!pending) {
        pending = sessionRequest(
          client,
          currentSession,
          'session_directory',
          { p_lookup: 'roles', user: userId },
          controller.signal,
        )
          .then((raw) => roleListSchema.parse(raw))
          .then((parsed) => {
            if (activeUser === userId) cache.set(userId, parsed)
            return parsed
          })
          .finally(() => {
            if (inflight.get(userId) === pending) inflight.delete(userId)
          })
        inflight.set(userId, pending)
      }
      void pending
        .then((parsed) => {
          if (!controller.signal.aborted && activeUser === userId) {
            roles.value = parsed
            loaded.value = true
          }
        })
        .catch(() => {
          if (!controller.signal.aborted && activeUser === userId) {
            roles.value = []
            loaded.value = true
          }
        })
    },
    { immediate: true, flush: 'sync' },
  )

  return {
    register,
    roles: computed(() => roles.value),
    loaded: computed(() => loaded.value),
  }
}

type Cache = { refs: number; stop: () => void; state: ReturnType<typeof createSessionRolesState> }
const instances = new WeakMap<object, Cache>()

/** Share a single actor-scoped role lookup across the shell and views, cached per signed-in user ID. */
export function useSessionRoles(enabled: () => boolean = () => true) {
  const app = useNuxtApp()
  let instance = instances.get(app)
  if (!instance) {
    const scope = effectScope(true)
    instance = { refs: 0, stop: () => scope.stop(), state: scope.run(createSessionRolesState)! }
    instances.set(app, instance)
  }
  const shared = instance
  shared.refs++
  const unregister = shared.state.register(enabled)
  onScopeDispose(() => {
    unregister()
    if (--shared.refs === 0) {
      shared.stop()
      instances.delete(app)
    }
  })
  return {
    roles: shared.state.roles,
    loaded: shared.state.loaded,
  }
}
