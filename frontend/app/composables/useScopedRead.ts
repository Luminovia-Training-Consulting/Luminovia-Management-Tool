import { ref, shallowRef, watch, type Ref } from 'vue'
import { usePortalAuth } from './usePortalAuth'
import {
  hashReader,
  invalidateQueryCacheForUser,
  peekCached,
  scopedCacheKey,
  swrRead,
} from '~/lib/query-cache'
import { withReadRetry } from '~/lib/read-retry'
import { accessDenied, type ScopedRpc } from '~/lib/scoped-rpc'

export interface ScopedReadOptions {
  cacheKey?: string
  ttlMs?: number
}

// Keep data cached per (userId, key) across route transitions using SWR background refresh.
// An older response cannot replace a new selection or leak across signed-in accounts.
export function useScopedRead<T>(
  request: Readonly<Ref<ScopedRpc | undefined>>,
  key: () => string,
  read: (rpc: ScopedRpc, key: string, signal?: AbortSignal) => Promise<T>,
  refreshMs = 0,
  options?: ScopedReadOptions,
) {
  const { session, permissions } = usePortalAuth()
  const value = shallowRef<T>()
  const state = ref<'loading' | 'unavailable' | 'denied'>('loading')
  const refreshError = ref(false)
  const revision = ref(0)
  const reload = () => revision.value++
  const readerId = options?.cacheKey ?? hashReader(read)
  const ttlMs = options?.ttlMs ?? (refreshMs > 0 ? Math.min(refreshMs, 30_000) : 30_000)
  let previousUserId = ''
  let previousLogicalKey = ''
  let previousRevision = 0
  let previousRpc: ScopedRpc | undefined

  watch(
    [request, key, () => session.value?.user.id ?? '', () => permissions.value.join(','), revision],
    ([rpc, target, userId, permKey, currentRevision], _, cleanup) => {
      const logicalKey = userId && target ? `sr:${readerId}:${permKey}:${target}` : ''
      const rpcRefreshedOnSameEntry =
        Boolean(logicalKey) &&
        previousLogicalKey === logicalKey &&
        previousRpc !== undefined &&
        rpc !== previousRpc
      previousRpc = rpc
      const explicitReload = currentRevision !== previousRevision || rpcRefreshedOnSameEntry
      previousRevision = currentRevision
      const entryKey = logicalKey ? scopedCacheKey(userId, logicalKey) : ''
      refreshError.value = false

      const isOffline = typeof navigator !== 'undefined' && !navigator.onLine
      if (!rpc || !userId || !target) {
        if (!rpc && isOffline && userId && target) {
          if (previousUserId && previousUserId !== userId) {
            value.value = undefined
          } else if (value.value === undefined && entryKey) {
            const cachedOffline = peekCached<T>(entryKey)
            if (cachedOffline !== undefined) value.value = cachedOffline
          }
          previousUserId = userId
          previousLogicalKey = logicalKey
          // Use 'unavailable' (the existing AsyncState error variant) when offline without cached data.
          state.value = value.value === undefined ? 'unavailable' : 'loading'
          return
        }
        value.value = undefined
        state.value = rpc ? 'loading' : 'denied'
        previousUserId = userId
        previousLogicalKey = ''
        return
      }

      if (previousUserId && previousUserId !== userId) {
        value.value = undefined
      }
      const sameEntry = previousUserId === userId && previousLogicalKey === logicalKey
      previousUserId = userId
      previousLogicalKey = logicalKey

      if (explicitReload) {
        invalidateQueryCacheForUser(userId, logicalKey)
      }

      const cached = explicitReload ? undefined : peekCached<T>(entryKey)
      if (cached !== undefined) {
        value.value = cached
        state.value = 'loading'
      } else if (!sameEntry || !explicitReload) {
        value.value = undefined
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
            invalidateQueryCacheForUser(userId, logicalKey)
          }
          const record = await swrRead(
            entryKey,
            ttlMs,
            (sharedSignal) =>
              new Promise<T>((resolve, reject) => {
                if (sharedSignal.aborted) {
                  reject(sharedSignal.reason ?? new DOMException('Aborted', 'AbortError'))
                  return
                }
                const onAbort = () => reject(sharedSignal.reason ?? new DOMException('Aborted', 'AbortError'))
                sharedSignal.addEventListener('abort', onAbort, { once: true })
                withReadRetry(() => read(rpc, target, sharedSignal), { signal: sharedSignal }).then(
                  (result) => {
                    sharedSignal.removeEventListener('abort', onAbort)
                    resolve(result)
                  },
                  (error) => {
                    sharedSignal.removeEventListener('abort', onAbort)
                    reject(error)
                  },
                )
              }),
            (fresh) => {
              if (!active) return
              value.value = fresh
              state.value = 'loading'
              refreshError.value = false
            },
            controller.signal,
          )
          if (!active) return
          value.value = record
          state.value = 'loading'
          refreshError.value = false
          scheduleNext()
        } catch (error) {
          if (!active || controller.signal.aborted) return
          if (typeof navigator !== 'undefined' && !navigator.onLine) {
            refreshError.value = value.value !== undefined
            state.value = value.value === undefined ? 'unavailable' : 'loading'
          } else if (accessDenied(error)) {
            invalidateQueryCacheForUser(userId, logicalKey)
            value.value = undefined
            refreshError.value = false
            state.value = 'denied'
          } else if (value.value === undefined) {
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
        if (state.value === 'unavailable' || value.value === undefined || refreshError.value || refreshMs) {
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
  return { value, state, refreshError, reload }
}
