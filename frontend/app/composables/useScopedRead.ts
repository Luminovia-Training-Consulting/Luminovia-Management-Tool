import { computed, ref, shallowRef, watch, type Ref } from 'vue'
import { useQuery } from '@tanstack/vue-query'
import { usePortalAuth } from './usePortalAuth'
import {
  DEFAULT_QUERY_GC_MS,
  SWR_STALE_WINDOW_MS,
  peekPortalQuery,
  portalQueryClient,
  portalQueryKey,
  removePortalQuery,
  setPortalQueryData,
} from '~/lib/query-client'
import { withReadRetry } from '~/lib/read-retry'
import { accessDenied, type ScopedRpc } from '~/lib/scoped-rpc'

export interface ScopedReadOptions {
  cacheKey?: string
  ttlMs?: number
}

const readerIds = new WeakMap<object, number>()
let nextReaderId = 1

function resolveReaderId(fn: object, explicit?: string): string {
  if (explicit) return explicit
  let id = readerIds.get(fn)
  if (!id) {
    id = nextReaderId++
    readerIds.set(fn, id)
  }
  return `fn-${id}`
}

/**
 * Keep data cached per `(userId, permKey, key)` in `@tanstack/vue-query` across route transitions.
 * Preserves writable `value` and `state` refs for callers that apply optimistic save updates or fail closed.
 */
export function useScopedRead<T>(
  request: Readonly<Ref<ScopedRpc | undefined>>,
  key: () => string,
  read: (rpc: ScopedRpc, key: string, signal?: AbortSignal) => Promise<T>,
  refreshMs = 0,
  options?: ScopedReadOptions,
) {
  const { session, permissions } = usePortalAuth()
  const internalValue = shallowRef<T>()
  const state = ref<'loading' | 'unavailable' | 'denied'>('loading')
  const refreshError = ref(false)
  const revision = ref(0)
  const readerId = resolveReaderId(read, options?.cacheKey)
  const ttlMs = options?.ttlMs ?? (refreshMs > 0 ? Math.min(refreshMs, 30_000) : 30_000)
  const gcTime = Math.max(ttlMs + SWR_STALE_WINDOW_MS, DEFAULT_QUERY_GC_MS)

  const userId = computed(() => session.value?.user.id ?? '')
  const permKey = computed(() => permissions.value.join(','))
  const targetKey = computed(() => key())
  const queryKey = computed(() =>
    portalQueryKey(userId.value, permKey.value, `sr:${readerId}`, targetKey.value),
  )
  const enabled = computed(() => Boolean(request.value && userId.value && targetKey.value))

  // Mount-time observer wired to the explicit singleton QueryClient so Vitest tests work without VueQueryPlugin.
  const query = useQuery<T>(
    {
      queryKey,
      enabled: false,
      staleTime: ttlMs,
      gcTime,
      retry: false,
      queryFn: ({ signal }) => {
        const rpc = request.value
        const target = targetKey.value
        if (!rpc || !target) {
          return Promise.reject(new DOMException('Unavailable', 'AbortError'))
        }
        return withReadRetry(() => read(rpc, target, signal), { signal })
      },
    },
    portalQueryClient,
  )

  const value = computed<T | undefined>({
    get: () => internalValue.value,
    set: (next) => {
      internalValue.value = next
      if (userId.value && targetKey.value) {
        if (next === undefined) removePortalQuery(queryKey.value)
        else setPortalQueryData(queryKey.value, next)
      }
    },
  })

  const reload = () => revision.value++
  let previousUserId = ''
  let previousKeyText = ''
  let previousRevision = 0
  let previousRpc: ScopedRpc | undefined

  watch(
    [request, targetKey, userId, permKey, revision],
    ([rpc, target, uid, perm, currentRevision], _, cleanup) => {
      const currentKey = portalQueryKey(uid, perm, `sr:${readerId}`, target)
      const keyText = uid && target ? `${uid}:${perm}:${target}` : ''
      const rpcRefreshedOnSameEntry =
        Boolean(keyText) && previousKeyText === keyText && previousRpc !== undefined && rpc !== previousRpc
      previousRpc = rpc
      const explicitReload = currentRevision !== previousRevision || rpcRefreshedOnSameEntry
      previousRevision = currentRevision
      refreshError.value = false

      const isOffline = typeof navigator !== 'undefined' && !navigator.onLine
      if (!rpc || !uid || !target) {
        if (!rpc && isOffline && uid && target) {
          if (previousUserId && previousUserId !== uid) {
            internalValue.value = undefined
          } else if (internalValue.value === undefined) {
            const cachedOffline = peekPortalQuery<T>(currentKey, ttlMs + SWR_STALE_WINDOW_MS)
            if (cachedOffline !== undefined) internalValue.value = cachedOffline
          }
          previousUserId = uid
          previousKeyText = keyText
          state.value = internalValue.value === undefined ? 'unavailable' : 'loading'
          return
        }
        internalValue.value = undefined
        state.value = rpc ? 'loading' : 'denied'
        previousUserId = uid
        previousKeyText = ''
        return
      }

      if (previousUserId && previousUserId !== uid) {
        internalValue.value = undefined
      }
      const sameEntry = previousUserId === uid && previousKeyText === keyText
      previousUserId = uid
      previousKeyText = keyText

      if (explicitReload) {
        removePortalQuery(currentKey)
      }

      const cached = explicitReload ? undefined : peekPortalQuery<T>(currentKey, ttlMs + SWR_STALE_WINDOW_MS)
      if (cached !== undefined) {
        internalValue.value = cached
        state.value = 'loading'
      } else if (!sameEntry || !explicitReload) {
        internalValue.value = undefined
        state.value = 'loading'
      }

      let active = true
      let pending = false
      let timer: ReturnType<typeof setTimeout> | undefined
      const controller = new AbortController()

      function scheduleNext() {
        if (!refreshMs || document.hidden || (typeof navigator !== 'undefined' && !navigator.onLine)) return
        const base = ttlMs > 0 && refreshMs <= ttlMs ? ttlMs + 1_000 : refreshMs
        const jitter = Math.floor(Math.random() * Math.min(5_000, Math.max(250, base * 0.1)))
        timer = setTimeout(() => void load(false), base + jitter)
      }

      async function load(forceFresh = false) {
        if (!active || !rpc || pending) return
        if (timer) clearTimeout(timer)
        pending = true
        try {
          if (forceFresh) {
            removePortalQuery(currentKey)
          }
          const existingState = portalQueryClient.getQueryState<T>(currentKey)
          const age =
            existingState && existingState.dataUpdatedAt > 0
              ? Date.now() - existingState.dataUpdatedAt
              : Infinity
          if (!forceFresh && existingState?.data !== undefined && age < ttlMs) {
            internalValue.value = existingState.data
            state.value = 'loading'
            refreshError.value = false
            scheduleNext()
            return
          }
          const record = await portalQueryClient.fetchQuery<T>({
            queryKey: currentKey,
            staleTime: forceFresh ? 0 : ttlMs,
            gcTime,
            retry: false,
            queryFn: async ({ signal }) => {
              const combined = AbortSignal.any([signal, controller.signal])
              return withReadRetry(() => read(rpc, target, combined), { signal: combined })
            },
          })
          if (!active || controller.signal.aborted) return
          internalValue.value = record
          state.value = 'loading'
          refreshError.value = false
          scheduleNext()
        } catch (error) {
          if (!active || controller.signal.aborted) return
          if (typeof navigator !== 'undefined' && !navigator.onLine) {
            refreshError.value = internalValue.value !== undefined
            state.value = internalValue.value === undefined ? 'unavailable' : 'loading'
          } else if (accessDenied(error)) {
            removePortalQuery(currentKey)
            internalValue.value = undefined
            refreshError.value = false
            state.value = 'denied'
          } else if (internalValue.value === undefined) {
            state.value = 'unavailable'
          } else {
            refreshError.value = forceFresh
            scheduleNext()
          }
        } finally {
          pending = false
        }
      }

      function visibility() {
        if (timer) clearTimeout(timer)
        if (!document.hidden && (typeof navigator === 'undefined' || navigator.onLine)) void load(false)
      }
      function online() {
        if (timer) clearTimeout(timer)
        if (
          state.value === 'unavailable' ||
          internalValue.value === undefined ||
          refreshError.value ||
          refreshMs
        ) {
          void load(false)
        }
      }
      if (refreshMs) document.addEventListener('visibilitychange', visibility)
      if (typeof window !== 'undefined') window.addEventListener('online', online)
      cleanup(() => {
        active = false
        controller.abort()
        if (timer) clearTimeout(timer)
        if (refreshMs) document.removeEventListener('visibilitychange', visibility)
        if (typeof window !== 'undefined') window.removeEventListener('online', online)
      })
      void load(explicitReload)
    },
    { immediate: true, flush: 'sync' },
  )

  // Keep reactive cache invalidations mirrored back when active observers refresh this entry.
  watch(
    query.data,
    (next) => {
      if (enabled.value && next !== undefined && next !== internalValue.value) {
        internalValue.value = next
      }
    },
    { flush: 'sync' },
  )

  return { value, state, refreshError, reload }
}
