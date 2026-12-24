import { computed, ref, shallowRef, watch } from 'vue'
import { useMutation, useQuery } from '@tanstack/vue-query'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import type { TemplateContext } from '~/lib/template-library'
import { courseFailure, type CourseFailure } from '~/lib/course-library'
import {
  DEFAULT_QUERY_GC_MS,
  SWR_STALE_WINDOW_MS,
  peekPortalQuery,
  portalQueryClient,
  portalQueryKey,
  removePortalQuery,
} from '~/lib/query-client'
import { withReadRetry } from '~/lib/read-retry'

const COURSE_QUERY_TTL_MS = 30_000
const COURSE_QUERY_GC_MS = Math.max(COURSE_QUERY_TTL_MS + SWR_STALE_WINDOW_MS, DEFAULT_QUERY_GC_MS)

export interface CourseQueryOptions {
  cacheKey?: string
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
  const retry = ref(0)
  const busy = ref(false)
  const warning = ref('')
  const transferError = ref('')
  const notice = ref('')
  const readerId = resolveReaderId(read, options?.cacheKey)
  const userId = computed(() => session.value?.user.id ?? '')
  const permKey = computed(() => permissions.value.join(','))
  const targetKey = computed(() => key())
  const queryKey = computed(() =>
    portalQueryKey(userId.value, permKey.value, `cq:${readerId}`, targetKey.value),
  )

  // Bind observer to explicit singleton QueryClient so standalone Vitest tests run without VueQueryPlugin.
  useQuery<T>(
    {
      queryKey,
      enabled: false,
      staleTime: COURSE_QUERY_TTL_MS,
      gcTime: COURSE_QUERY_GC_MS,
      retry: false,
      queryFn: ({ signal }) => {
        const latest = session.value
        if (!client || !latest || latest.user.id !== userId.value) {
          return Promise.reject(new Error('denied'))
        }
        return withReadRetry(() => read({ client, session: latest, signal }), { signal })
      },
    },
    portalQueryClient,
  )

  const saveMutation = useMutation(
    {
      retry: false,
      mutationFn: (payload: {
        ctx: TemplateContext
        record: T
        write: (ctx: TemplateContext, record: T) => Promise<unknown>
      }) => payload.write(payload.ctx, payload.record),
    },
    portalQueryClient,
  )

  const transferMutation = useMutation(
    {
      retry: false,
      mutationFn: (payload: {
        ctx: TemplateContext
        record: T
        operation: (ctx: TemplateContext, record: T) => Promise<unknown>
      }) => payload.operation(payload.ctx, payload.record),
    },
    portalQueryClient,
  )

  let current: TemplateContext | undefined
  let previousRetry = 0
  let previousUserId = ''
  let previousKeyText = ''
  let pendingLoad: Promise<void> = Promise.resolve()

  watch(
    [targetKey, userId, permKey, retry],
    ([target, uid, perm, currentRetry], [last, previousUser, auth], cleanup) => {
      const explicitReload = currentRetry !== previousRetry
      previousRetry = currentRetry
      const controller = new AbortController()
      cleanup(() => controller.abort())
      current = undefined
      busy.value = false
      warning.value = ''
      transferError.value = ''
      if (last !== target || uid !== previousUser || perm !== auth) notice.value = ''
      status.value = 'loading'
      const actor = session.value
      if (!client || !actor || !uid) {
        value.value = undefined
        previousUserId = ''
        previousKeyText = ''
        status.value = 'denied'
        pendingLoad = Promise.resolve()
        return
      }
      if (!target) {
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
      const cached = explicitReload
        ? undefined
        : peekPortalQuery<T>(currentKey, COURSE_QUERY_TTL_MS + SWR_STALE_WINDOW_MS)
      if (cached !== undefined) {
        value.value = cached
      } else if (!sameEntry || !explicitReload) {
        value.value = undefined
      }

      const signal = controller.signal
      current = { client, session: actor, signal }
      pendingLoad = portalQueryClient
        .fetchQuery<T>({
          queryKey: currentKey,
          staleTime: explicitReload ? 0 : COURSE_QUERY_TTL_MS,
          gcTime: COURSE_QUERY_GC_MS,
          retry: false,
          queryFn: async ({ signal: querySignal }) => {
            const combined = AbortSignal.any([querySignal, signal])
            return withReadRetry(
              () => {
                const latest = session.value
                if (!latest || latest.user.id !== uid) {
                  return Promise.reject(new Error('denied'))
                }
                return read({ client, session: latest, signal: combined })
              },
              { signal: combined },
            )
          },
        })
        .then((result) => {
          if (!signal.aborted) {
            value.value = result
            status.value = result === undefined ? 'empty' : 'loading'
          }
        })
        .catch((error) => {
          if (signal.aborted) return
          const failure =
            error instanceof Error && error.message === 'denied' ? 'denied' : courseFailure(error)
          if (failure === 'denied') {
            removePortalQuery(currentKey)
            value.value = undefined
            status.value = 'denied'
          } else if (value.value === undefined) {
            status.value = failure
          }
        })
    },
    { immediate: true, flush: 'sync' },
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
