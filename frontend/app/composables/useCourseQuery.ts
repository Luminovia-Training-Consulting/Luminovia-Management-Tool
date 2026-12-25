import { computed, ref, shallowRef, watch } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import { usePortalMutation, usePortalQuery } from './usePortalQuery'
import type { TemplateContext } from '~/lib/template-library'
import { courseFailure, type CourseFailure } from '~/lib/course-library'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import {
  DEFAULT_QUERY_GC_MS,
  DEFAULT_QUERY_STALE_MS,
  SWR_STALE_WINDOW_MS,
  peekPortalQuery,
  portalQueryClient,
  portalQueryKey,
  removePortalQuery,
} from '~/lib/query-client'
import { withReadRetry } from '~/lib/read-retry'

const COURSE_QUERY_TTL_MS = DEFAULT_QUERY_STALE_MS
const COURSE_QUERY_GC_MS = Math.max(COURSE_QUERY_TTL_MS + SWR_STALE_WINDOW_MS, DEFAULT_QUERY_GC_MS)
const COURSE_READ_TIMEOUT_MS = 45_000

export interface CourseQueryOptions {
  cacheKey?: string
  staleTime?: number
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

/** Invalidate pending reads and writes whenever the actor or selected resource changes. */
export function useCourseQuery<T>(
  key: () => string,
  read: (ctx: TemplateContext) => Promise<T>,
  options?: CourseQueryOptions,
) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()
  const value = shallowRef<T>()
  const status = ref<CourseFailure | 'loading' | 'empty'>('loading')
  const refreshError = ref(false)
  const retry = ref(0)
  const busy = ref(false)
  const warning = ref('')
  const transferError = ref('')
  const notice = ref('')
  const readerId = resolveReaderId(read, options?.cacheKey)
  const ttlMs = options?.staleTime ?? COURSE_QUERY_TTL_MS
  const gcTime = Math.max(ttlMs + SWR_STALE_WINDOW_MS, COURSE_QUERY_GC_MS)
  const userId = computed(() => session.value?.user.id ?? '')
  const permKey = computed(() => permissions.value.join(','))
  const targetKey = computed(() => key())

  const enabled = computed(() => Boolean(client && session.value && userId.value && targetKey.value))

  // Consolidate onto usePortalQuery so invalidations refetch active observers in place
  // and standalone Vitest tests run without VueQueryPlugin.
  const query = usePortalQuery<T>({
    key: () => [`cq:${readerId}`, targetKey.value],
    enabled,
    staleTime: ttlMs,
    gcTime,
    retry: false,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
    queryFn: (signal) => {
      const latest = session.value
      if (!client || !latest || latest.user.id !== userId.value) {
        return Promise.reject(new Error('denied'))
      }
      return withReadRetry(
        () => {
          const attemptSignal = abortSignalAny([signal, abortSignalTimeout(COURSE_READ_TIMEOUT_MS)])
          return read({ client, session: latest, signal: attemptSignal })
        },
        { signal },
      )
    },
  })

  const saveMutation = usePortalMutation({
    retry: false,
    mutationFn: (payload: {
      ctx: TemplateContext
      record: T
      write: (ctx: TemplateContext, record: T) => Promise<unknown>
    }) => payload.write(payload.ctx, payload.record),
  })

  const transferMutation = usePortalMutation({
    retry: false,
    mutationFn: (payload: {
      ctx: TemplateContext
      record: T
      operation: (ctx: TemplateContext, record: T) => Promise<unknown>
    }) => payload.operation(payload.ctx, payload.record),
  })

  let current: TemplateContext | undefined
  let previousRetry = 0
  let previousUserId = ''
  let previousKeyText = ''
  let pendingLoad: Promise<void> = Promise.resolve()
  let activeHandleError: ((error: unknown) => void) | undefined

  watch(
    [targetKey, userId, permKey, retry],
    ([target, uid, perm, currentRetry], [last, previousUser, auth], cleanup) => {
      const explicitReload = currentRetry !== previousRetry
      previousRetry = currentRetry
      const controller = new AbortController()
      let active = true
      cleanup(() => {
        active = false
        controller.abort()
      })
      current = undefined
      busy.value = false
      warning.value = ''
      transferError.value = ''
      refreshError.value = false
      if (last !== target || uid !== previousUser || perm !== auth) notice.value = ''
      status.value = 'loading'
      const actor = session.value
      if (!client || !actor || !uid) {
        activeHandleError = undefined
        value.value = undefined
        previousUserId = ''
        previousKeyText = ''
        status.value = 'denied'
        pendingLoad = Promise.resolve()
        return
      }
      if (!target) {
        activeHandleError = undefined
        value.value = undefined
        previousUserId = uid
        previousKeyText = ''
        status.value = 'empty'
        pendingLoad = Promise.resolve()
        return
      }
      const currentKey = portalQueryKey(uid, perm, `cq:${readerId}`, target)
      const keyText = `${uid}:${perm}:${target}`
      const sameEntry = previousUserId === uid && previousKeyText === keyText
      if (previousUserId && previousUserId !== uid) {
        value.value = undefined
      }
      previousUserId = uid
      previousKeyText = keyText

      if (explicitReload) {
        removePortalQuery(currentKey)
      }
      const cached = explicitReload ? undefined : peekPortalQuery<T>(currentKey, ttlMs + SWR_STALE_WINDOW_MS)
      if (cached !== undefined) {
        value.value = cached
      } else if (!sameEntry || !explicitReload) {
        value.value = undefined
      }

      const signal = controller.signal
      current = { client, session: actor, signal }

      const handleError = (error: unknown) => {
        if (!active || signal.aborted) return
        const failure = error instanceof Error && error.message === 'denied' ? 'denied' : courseFailure(error)
        if (failure === 'denied') {
          removePortalQuery(currentKey)
          value.value = undefined
          refreshError.value = false
          status.value = 'denied'
        } else if (value.value === undefined) {
          refreshError.value = false
          status.value = failure
        } else {
          refreshError.value = true
        }
      }

      activeHandleError = handleError
      cleanup(() => {
        if (activeHandleError === handleError) activeHandleError = undefined
      })

      if (explicitReload) {
        pendingLoad = query
          .refetch()
          .then((result) => {
            if (!active || signal.aborted) return
            if (result.isError) {
              handleError(result.error)
              return
            }
            if (result.data !== undefined) {
              value.value = result.data
              refreshError.value = false
              status.value = 'loading'
            } else {
              status.value = 'empty'
            }
          })
          .catch(handleError)
      } else {
        const existingState = portalQueryClient.getQueryState<T>(currentKey)
        const age =
          existingState && existingState.dataUpdatedAt > 0
            ? Date.now() - existingState.dataUpdatedAt
            : Infinity
        if (existingState?.data !== undefined && !existingState.isInvalidated && age < ttlMs) {
          value.value = existingState.data
          refreshError.value = false
          status.value = 'loading'
        }
        pendingLoad = Promise.resolve()
      }
    },
    { immediate: true, flush: 'sync' },
  )

  watch(
    [query.data, query.isError, query.error, query.fetchStatus, query.dataUpdatedAt],
    ([nextData, isError, err, fetchStatus]) => {
      if (!enabled.value || fetchStatus === 'fetching') return
      if (isError) {
        activeHandleError?.(err)
        return
      }
      if (nextData !== undefined) {
        if (nextData !== value.value) value.value = nextData
        refreshError.value = false
        status.value = 'loading'
      }
    },
    { flush: 'sync' },
  )

  function freshContext(): TemplateContext | undefined {
    const ctx = current
    const latest = session.value
    if (!ctx || !latest || latest.user.id !== ctx.session.user.id) return undefined
    return { client: ctx.client, session: latest, signal: ctx.signal }
  }

  async function reloadAndWait() {
    retry.value++
    await pendingLoad
  }

  async function save(
    write: (ctx: TemplateContext, record: T) => Promise<unknown>,
    message = 'Änderung gespeichert.',
  ) {
    const ctx = freshContext()
    if (!ctx || busy.value || value.value === undefined) return
    busy.value = true
    warning.value = ''
    notice.value = ''
    try {
      await saveMutation.mutateAsync({ ctx, record: value.value, write })
      if (ctx.signal.aborted) return
      notice.value = message
      retry.value++
    } catch (error) {
      if (!ctx.signal.aborted)
        warning.value =
          courseFailure(error) === 'denied' || (error instanceof Error && error.message === 'denied')
            ? 'Keine Berechtigung. Bitte aktualisieren.'
            : 'Die Änderung konnte nicht bestätigt werden. Bitte vor einem neuen Versuch den Stand aktualisieren.'
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  async function transfer(
    operation: (ctx: TemplateContext, record: T) => Promise<unknown>,
    failure = 'Dateiübertragung fehlgeschlagen. Bitte prüfen und erneut versuchen.',
  ) {
    const ctx = freshContext()
    if (!ctx || busy.value || value.value === undefined) return
    busy.value = true
    warning.value = ''
    transferError.value = notice.value = ''
    try {
      await transferMutation.mutateAsync({ ctx, record: value.value, operation })
    } catch (error) {
      if (!ctx.signal.aborted)
        transferError.value = courseFailure(error) === 'denied' ? 'Keine Berechtigung.' : failure
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  return {
    value,
    status,
    refreshError,
    reload: () => retry.value++,
    reloadAndWait,
    busy,
    warning,
    notice,
    save,
    transfer,
    transferError,
  }
}
