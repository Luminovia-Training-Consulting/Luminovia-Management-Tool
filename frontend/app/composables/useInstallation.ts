import { useNuxtApp, useRuntimeConfig } from '#imports'
import { effectScope, onScopeDispose, readonly, ref, shallowRef, watch } from 'vue'
import { usePortalAuth } from './usePortalAuth'
import { usePortal } from './usePortal'
import { parseInstallation, readInstallation, type Installation } from '~/lib/installation'
import {
  REFERENCE_QUERY_STALE_MS,
  peekPortalQuery,
  portalBootstrapKey,
  registerPortalCacheClearHook,
  registerPortalDomainInvalidationHook,
  removePortalQuery,
  setPortalQueryData,
} from '~/lib/query-client'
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
  let lastRefreshRevision = 0

  function readSeeded(userId: string): Installation | null {
    const rawCaps = peekPortalQuery<Record<string, unknown>>(
      portalBootstrapKey(userId, 'installation_capabilities'),
      REFERENCE_QUERY_STALE_MS,
    )
    if (!rawCaps) return null
    try {
      const parsed = parseInstallation(config, rawCaps)
      if (parsed.academy) {
        const access = peekPortalQuery<boolean>(
          portalBootstrapKey(userId, 'portal_access'),
          REFERENCE_QUERY_STALE_MS,
        )
        if (access !== true) return null
      }
      return parsed
    } catch {
      return null
    }
  }

  function triggerRefresh() {
    if (activeUserId) {
      removePortalQuery(portalBootstrapKey(activeUserId, 'installation_capabilities'))
    }
    retry.value++
  }

  const unregisterClear = registerPortalCacheClearHook(() => {
    activeUserId = ''
    capabilities.value = null
    state.value = 'denied'
  })

  const unregisterInvalidation = registerPortalDomainInvalidationHook((prefixes) => {
    if (prefixes.some((p) => p === 'installation' || p === 'bootstrap' || p === '')) {
      triggerRefresh()
    }
  })

  watch(
    [() => session.value?.user.id, authenticated, retry],
    ([userId, isAuthenticated, currentRetry], _, cleanup) => {
      const explicitRefresh = currentRetry !== lastRefreshRevision
      lastRefreshRevision = currentRetry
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

      if (!explicitRefresh) {
        const seeded = readSeeded(userId)
        if (seeded) {
          capabilities.value = seeded
          state.value = 'ready'
        }
      }

      const controller = new AbortController()
      const { signal } = controller
      const refresh = async () => {
        if (typeof document !== 'undefined' && document.hidden) return
        if (typeof navigator !== 'undefined' && !navigator.onLine) {
          if (capabilities.value === null) state.value = 'unavailable'
          return
        }
        try {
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
          setPortalQueryData(portalBootstrapKey(userId, 'portal_access'), true)
          setPortalQueryData(portalBootstrapKey(userId, 'installation_capabilities'), {
            edition: flags.edition,
            installation_id: config.installationId,
            licence_status: flags.writable ? 'active' : 'grace',
            lms_available: flags.lms,
            marketplace_available: !flags.academy,
            company_premium_switch_available: !flags.academy && flags.lms,
            ...(flags.academy && !flags.lms ? { academy_standard_only: true } : {}),
          })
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
      }
      const handleOnline = () => {
        if (state.value === 'denied') return
        if (capabilities.value === null || state.value !== 'ready') triggerRefresh()
      }
      const handleVisibility = () => {
        if (state.value === 'denied') return
        if (typeof document !== 'undefined' && !document.hidden && capabilities.value === null) {
          triggerRefresh()
        }
      }
      if (typeof window !== 'undefined') window.addEventListener('online', handleOnline)
      if (typeof document !== 'undefined') document.addEventListener('visibilitychange', handleVisibility)
      cleanup(() => {
        controller.abort()
        if (typeof window !== 'undefined') window.removeEventListener('online', handleOnline)
        if (typeof document !== 'undefined')
          document.removeEventListener('visibilitychange', handleVisibility)
      })
      if (explicitRefresh || capabilities.value === null) {
        void refresh()
      }
    },
    { immediate: true, flush: 'sync' },
  )

  onScopeDispose(() => {
    unregisterClear()
    unregisterInvalidation()
  })

  return { capabilities: readonly(capabilities), state: readonly(state), refresh: triggerRefresh }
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
