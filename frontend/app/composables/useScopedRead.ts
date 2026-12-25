import { computed, ref, shallowRef, watch, type Ref } from 'vue'
import { usePortalAuth } from './usePortalAuth'
import { usePortalQuery } from './usePortalQuery'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import {
  DEFAULT_QUERY_GC_MS,
  DEFAULT_QUERY_STALE_MS,
  SWR_STALE_WINDOW_MS,
  peekPortalQuery,
  portalQueryClient,
  portalQueryKey,
  removePortalQuery,
  setPortalQueryData,
} from '~/lib/query-client'
import { withReadRetry } from '~/lib/read-retry'
import { accessDenied, type ScopedRpc } from '~/lib/scoped-rpc'

const SCOPED_READ_TIMEOUT_MS = 45_000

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
  const ttlMs = options?.ttlMs ?? (refreshMs > 0 ? refreshMs : DEFAULT_QUERY_STALE_MS)
  const gcTime = Math.max(ttlMs + SWR_STALE_WINDOW_MS, DEFAULT_QUERY_GC_MS)

  const userId = computed(() => session.value?.user.id ?? '')
  const permKey = computed(() => permissions.value.join(','))
  const targetKey = computed(() => key())
  const queryKey = computed(() =>
    portalQueryKey(userId.value, permKey.value, `sr:${readerId}`, targetKey.value),
  )
  const enabled = computed(() => Boolean(request.value && userId.value && targetKey.value))

  // Consolidate onto usePortalQuery so invalidations refetch active observers in place
  // and standalone Vitest tests work without VueQueryPlugin.
  const query = usePortalQuery<T>({
    key: () => [`sr:${readerId}`, targetKey.value],
    enabled,
    staleTime: ttlMs,
    gcTime,
    retry: false,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
    queryFn: (signal) => {
      const rpc = request.value
      const target = targetKey.value
      if (!rpc || !target) {
        return Promise.reject(new DOMException('Unavailable', 'AbortError'))
      }
      return withReadRetry(
        () => {
          const attemptSignal = abortSignalAny([signal, abortSignalTimeout(SCOPED_READ_TIMEOUT_MS)])
          return read(rpc, target, attemptSignal)
        },
        { signal },
      )
    },
  })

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
  let activeSchedule: (() => void) | undefined
  let activeHandleError: ((error: unknown, forceFresh: boolean) => void) | undefined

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
        activeSchedule = undefined
        activeHandleError = undefined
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
      } else if (internalValue.value === undefined) {
        state.value = 'loading'
      }

      let active = true
      let pending = false
      let denied = false
      let timer: ReturnType<typeof setTimeout> | undefined

      function scheduleNext() {
        if (
          !active ||
          !refreshMs ||
          denied ||
          document.hidden ||
          (typeof navigator !== 'undefined' && !navigator.onLine)
        )
          return
        if (timer) clearTimeout(timer)
        const base = ttlMs > 0 && refreshMs <= ttlMs ? ttlMs + 1_000 : refreshMs
        const jitter = Math.floor(Math.random() * Math.min(5_000, Math.max(250, base * 0.1)))
        timer = setTimeout(() => void load(false), base + jitter)
      }

      function handleError(error: unknown, forceFresh: boolean) {
        if (!active) return
        if (typeof navigator !== 'undefined' && !navigator.onLine) {
          refreshError.value = internalValue.value !== undefined
          state.value = internalValue.value === undefined ? 'unavailable' : 'loading'
        } else if (accessDenied(error)) {
          denied = true
          if (timer) clearTimeout(timer)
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
      }

      async function load(forceFresh = false) {
        if (!active || !rpc || pending) return
        if (timer) clearTimeout(timer)
        const existingState = portalQueryClient.getQueryState<T>(currentKey)
        const age =
          existingState && existingState.dataUpdatedAt > 0
            ? Date.now() - existingState.dataUpdatedAt
            : Infinity
        if (!forceFresh && existingState?.data !== undefined && !existingState.isInvalidated && age < ttlMs) {
          internalValue.value = existingState.data
          state.value = 'loading'
          refreshError.value = false
          scheduleNext()
          return
        }
        if (!forceFresh && existingState?.fetchStatus === 'fetching') return
        pending = true
        denied = false
        try {
          if (forceFresh) {
            removePortalQuery(currentKey)
          }
          const result = await query.refetch()
          if (!active) return
          if (result.isError) {
            handleError(result.error, forceFresh)
            return
          }
          if (result.data !== undefined) {
            internalValue.value = result.data
            state.value = 'loading'
            refreshError.value = false
          }
          scheduleNext()
        } catch (error) {
          if (!active) return
          handleError(error, forceFresh)
        } finally {
          pending = false
        }
      }

      activeSchedule = scheduleNext
      activeHandleError = handleError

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
        if (activeSchedule === scheduleNext) activeSchedule = undefined
        if (activeHandleError === handleError) activeHandleError = undefined
        if (timer) clearTimeout(timer)
        if (refreshMs) document.removeEventListener('visibilitychange', visibility)
        if (typeof window !== 'undefined') window.removeEventListener('online', online)
      })

      if (explicitReload) {
        void load(true)
      } else {
        const existingState = portalQueryClient.getQueryState<T>(currentKey)
        const age =
          existingState && existingState.dataUpdatedAt > 0
            ? Date.now() - existingState.dataUpdatedAt
            : Infinity
        if (existingState?.data !== undefined && !existingState.isInvalidated && age < ttlMs) {
          internalValue.value = existingState.data
          state.value = 'loading'
          refreshError.value = false
          scheduleNext()
        }
      }
    },
    { immediate: true, flush: 'sync' },
  )

  // Mirror reactive cache updates, invalidation refetches, and errors back into writable refs.
  watch(
    [query.data, query.isError, query.error, query.fetchStatus, query.dataUpdatedAt],
    ([nextData, isError, err, fetchStatus]) => {
      if (!enabled.value) return
      if (fetchStatus === 'fetching') return
      if (isError) {
        activeHandleError?.(err, false)
        return
      }
      if (nextData !== undefined) {
        if (nextData !== internalValue.value) {
          internalValue.value = nextData
        }
        state.value = 'loading'
        refreshError.value = false
        activeSchedule?.()
      }
    },
    { flush: 'sync' },
  )

  return { value, state, refreshError, reload }
}
