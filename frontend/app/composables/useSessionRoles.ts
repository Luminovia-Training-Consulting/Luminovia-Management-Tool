import { useNuxtApp } from '#app'
import { computed, effectScope, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import { sessionRequest } from '~/lib/order-request'
import { accessDenied, sleepAbortable } from '~/lib/scoped-rpc'

const roleListSchema = z.array(z.string())
const ROLE_RETRY_DELAY_MS = 250

type RoleFailure = 'denied' | 'unavailable'
type InflightLookup = { controller: AbortController; promise: Promise<readonly string[]> }

function createSessionRolesState() {
  const client = usePortal()
  const { authenticated, session } = usePortalAuth()
  const roles = shallowRef<readonly string[]>([])
  const loaded = ref(false)
  const error = ref<RoleFailure | null>(null)
  const retryCount = ref(0)
  const sources = shallowRef<readonly (() => boolean)[]>([])
  const shouldFetch = computed(() => sources.value.some((fn) => fn()))
  const cache = new Map<string, readonly string[]>()
  const inflight = new Map<string, InflightLookup>()
  let activeUser = ''

  function clearInflight() {
    for (const entry of inflight.values()) {
      entry.controller.abort()
    }
    inflight.clear()
  }

  function register(enabled: () => boolean) {
    sources.value = [...sources.value, enabled]
    return () => {
      sources.value = sources.value.filter((item) => item !== enabled)
    }
  }

  function retry() {
    error.value = null
    retryCount.value++
  }

  async function fetchRolesForUser(userId: string, signal: AbortSignal): Promise<readonly string[]> {
    const portalClient = client
    if (!portalClient) throw Object.assign(new Error('denied'), { code: '42501' })
    let lastError: unknown
    for (let attempt = 0; attempt < 2; attempt++) {
      const currentSession = session.value
      if (!currentSession || currentSession.user.id !== userId) {
        throw new Error('session_changed')
      }
      try {
        const raw = await sessionRequest(
          portalClient,
          currentSession,
          'session_directory',
          { p_lookup: 'roles', user: userId },
          signal,
        )
        const parsed = roleListSchema.parse(raw)
        if (activeUser === userId) cache.set(userId, parsed)
        return parsed
      } catch (err) {
        lastError = err
        if (signal.aborted || attempt === 1 || accessDenied(err)) throw err
        await sleepAbortable(ROLE_RETRY_DELAY_MS, signal)
      }
    }
    throw lastError
  }

  watch(
    [authenticated, () => session.value?.user.id, shouldFetch, retryCount],
    ([isAuthenticated, userId, needed], _, cleanup) => {
      if (!isAuthenticated || !client || !session.value || !userId) {
        activeUser = ''
        cache.clear()
        clearInflight()
        roles.value = []
        loaded.value = false
        error.value = null
        return
      }
      if (activeUser && activeUser !== userId) {
        cache.clear()
        clearInflight()
      }
      activeUser = userId
      const cached = cache.get(userId)
      if (cached) {
        roles.value = cached
        loaded.value = true
        error.value = null
        return
      }
      if (!needed) {
        roles.value = []
        loaded.value = false
        error.value = null
        return
      }
      roles.value = []
      loaded.value = false
      error.value = null
      let active = true
      cleanup(() => {
        active = false
      })
      let lookup = inflight.get(userId)
      if (!lookup) {
        const controller = new AbortController()
        const promise = fetchRolesForUser(userId, controller.signal).finally(() => {
          if (inflight.get(userId)?.controller === controller) inflight.delete(userId)
        })
        lookup = { controller, promise }
        inflight.set(userId, lookup)
      }
      void lookup.promise
        .then((parsed) => {
          if (active && activeUser === userId) {
            roles.value = parsed
            loaded.value = true
            error.value = null
          }
        })
        .catch((err) => {
          if (active && activeUser === userId && !lookup.controller.signal.aborted) {
            // Keep loaded=false so transient failures never masquerade as an empty role list.
            roles.value = []
            loaded.value = false
            error.value = accessDenied(err) ? 'denied' : 'unavailable'
          }
        })
    },
    { immediate: true, flush: 'sync' },
  )

  onScopeDispose(() => {
    clearInflight()
  })

  return {
    register,
    retry,
    roles: computed(() => roles.value),
    loaded: computed(() => loaded.value),
    error: computed(() => error.value),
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
    error: shared.state.error,
    retry: shared.state.retry,
  }
}
