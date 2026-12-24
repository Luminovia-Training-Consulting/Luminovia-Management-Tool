import { ref, shallowRef, watch } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import type { TemplateContext } from '~/lib/template-library'
import { courseFailure, type CourseFailure } from '~/lib/course-library'
import { invalidateQueryCacheForUser, peekCached, scopedCacheKey, swrRead } from '~/lib/query-cache'

const COURSE_QUERY_TTL_MS = 30_000

function hashReader(fn: (...args: never[]) => unknown): string {
  const source = `${fn.name}:${Function.prototype.toString.call(fn)}`
  let hash = 0x811c9dc5
  for (let i = 0; i < source.length; i++) {
    hash ^= source.charCodeAt(i)
    hash = Math.imul(hash, 0x01000193)
  }
  return (hash >>> 0).toString(16)
}

export interface CourseQueryOptions {
  cacheKey?: string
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
  const readerId = options?.cacheKey ?? hashReader(read)
  let current: TemplateContext | undefined
  let previousRetry = 0
  let previousUserId = ''
  let previousLogicalKey = ''
  let pendingLoad: Promise<void> = Promise.resolve()

  watch(
    [key, () => session.value?.user.id ?? '', () => permissions.value.join(','), retry],
    ([target, userId, permKey, currentRetry], [last, previousUser, auth], cleanup) => {
      const explicitReload = currentRetry !== previousRetry
      previousRetry = currentRetry
      const controller = new AbortController()
      cleanup(() => controller.abort())
      current = undefined
      busy.value = false
      warning.value = ''
      transferError.value = ''
      if (last !== target || userId !== previousUser || permKey !== auth) notice.value = ''
      status.value = 'loading'
      const actor = session.value
      if (!client || !actor || !userId) {
        value.value = undefined
        previousUserId = ''
        previousLogicalKey = ''
        status.value = 'denied'
        pendingLoad = Promise.resolve()
        return
      }
      if (!target) {
        value.value = undefined
        previousUserId = userId
        previousLogicalKey = ''
        status.value = 'empty'
        pendingLoad = Promise.resolve()
        return
      }
      const logicalKey = `cq:${readerId}:${permKey}:${target}`
      const entryKey = scopedCacheKey(userId, logicalKey)
      const sameEntry = previousUserId === userId && previousLogicalKey === logicalKey
      if (previousUserId && previousUserId !== userId) {
        value.value = undefined
      }
      previousUserId = userId
      previousLogicalKey = logicalKey

      if (explicitReload) {
        invalidateQueryCacheForUser(userId, logicalKey)
      }
      const cached = explicitReload ? undefined : peekCached<T>(entryKey)
      if (cached !== undefined) {
        value.value = cached
      } else if (!sameEntry || !explicitReload) {
        value.value = undefined
      }

      const signal = controller.signal
      current = { client, session: actor, signal }
      pendingLoad = swrRead(
        entryKey,
        COURSE_QUERY_TTL_MS,
        (sharedSignal) => {
          const latest = session.value
          if (!latest || latest.user.id !== userId) {
            return Promise.reject(new Error('denied'))
          }
          return read({ client, session: latest, signal: sharedSignal })
        },
        (fresh) => {
          if (!signal.aborted) {
            value.value = fresh
            status.value = fresh === undefined ? 'empty' : 'loading'
          }
        },
        signal,
      )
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
            invalidateQueryCacheForUser(userId, logicalKey)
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
      await write(ctx, value.value)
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
      await operation(ctx, value.value)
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
