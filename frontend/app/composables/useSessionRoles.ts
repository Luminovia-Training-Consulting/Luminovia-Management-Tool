import { useNuxtApp } from '#imports'
import { computed, effectScope, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import { sessionReadRequest } from '~/lib/order-request'
import {
  REFERENCE_QUERY_STALE_MS,
  peekPortalQuery,
  portalBootstrapKey,
  registerPortalCacheClearHook,
  removePortalQuery,
  setPortalQueryData,
} from '~/lib/query-client'
import { withReadRetry } from '~/lib/read-retry'
import { accessDenied } from '~/lib/scoped-rpc'

const roleListSchema = z.array(z.string())
const ROLES_CACHE_TTL_MS = REFERENCE_QUERY_STALE_MS

type RoleFailure = 'denied' | 'unavailable'
type CachedRoles = { roles: readonly string[]; fetchedAt: number }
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
  const cache = new Map<string, CachedRoles>()
  const inflight = new Map<string, InflightLookup>()
  let activeUser = ''

  function clearInflight() {
    for (const entry of inflight.values()) {
      entry.controller.abort()
    }
    inflight.clear()
  }

  function resetAll() {
    activeUser = ''
    cache.clear()
    clearInflight()
    roles.value = []
    loaded.value = false
    error.value = null
  }

  const unregisterClear = registerPortalCacheClearHook(resetAll)

  function register(enabled: () => boolean) {
    sources.value = [...sources.value, enabled]
    return () => {
      sources.value = sources.value.filter((item) => item !== enabled)
    }
  }

  function retry() {
    if (activeUser) {
      cache.delete(activeUser)
      removePortalQuery(portalBootstrapKey(activeUser, 'session_directory', 'roles'))
    }
    clearInflight()
    error.value = null
    retryCount.value++
  }

  function readCachedRoles(userId: string): readonly string[] | undefined {
    const local = cache.get(userId)
    if (local && Date.now() - local.fetchedAt < ROLES_CACHE_TTL_MS) {
      return local.roles
    }
    if (local) cache.delete(userId)
    const seeded = peekPortalQuery<readonly string[]>(
      portalBootstrapKey(userId, 'session_directory', 'roles'),
      ROLES_CACHE_TTL_MS,
    )
    if (seeded) {
      const parsed = roleListSchema.safeParse(seeded)
      if (parsed.success) {
        cache.set(userId, { roles: parsed.data, fetchedAt: Date.now() })
        return parsed.data
      }
    }
    return undefined
  }

  async function fetchRolesForUser(userId: string, signal: AbortSignal): Promise<readonly string[]> {
    const portalClient = client
    if (!portalClient) throw Object.assign(new Error('denied'), { code: '42501' })
    const parsed = await withReadRetry(
      async () => {
        const currentSession = session.value
        if (!currentSession || currentSession.user.id !== userId) {
          throw new Error('session_changed')
        }
        const raw = await sessionReadRequest(
          portalClient,
          currentSession,
          'session_directory',
          { p_lookup: 'roles', user: userId },
          signal,
        )
        return roleListSchema.parse(raw)
      },
      { signal },
    )
    if (activeUser === userId) {
      cache.set(userId, { roles: parsed, fetchedAt: Date.now() })
      setPortalQueryData(portalBootstrapKey(userId, 'session_directory', 'roles'), parsed)
    }
    return parsed
  }

  watch(
    [authenticated, () => session.value?.user.id, shouldFetch, retryCount],
    ([isAuthenticated, userId, needed], _, cleanup) => {
      if (!isAuthenticated || !client || !session.value || !userId) {
        resetAll()
        return
      }
      if (activeUser && activeUser !== userId) {
        cache.clear()
        clearInflight()
      }
      activeUser = userId
      const cached = readCachedRoles(userId)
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
    unregisterClear()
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
