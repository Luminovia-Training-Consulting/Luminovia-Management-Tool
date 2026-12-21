import { ref, shallowRef, watch } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import type { TemplateContext } from '~/lib/template-library'
import { courseFailure, type CourseFailure } from '~/lib/course-library'

/** Invalidate pending reads and writes whenever the actor or selected resource changes. */
export function useCourseQuery<T>(key: () => string, read: (ctx: TemplateContext) => Promise<T>) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()
  const value = shallowRef<T>()
  const status = ref<CourseFailure | 'loading'>('loading')
  const retry = ref(0)
  const busy = ref(false)
  const warning = ref('')
  const transferError = ref('')
  const notice = ref('')
  let current: TemplateContext | undefined
  watch(
    [key, () => session.value?.access_token, () => permissions.value.join(','), retry],
    ([target, token, roles], [last, previous, auth], cleanup) => {
      const controller = new AbortController()
      cleanup(() => controller.abort())
      current = undefined
      value.value = undefined
      busy.value = false
      warning.value = ''
      transferError.value = ''
      if (last !== target || token !== previous || roles !== auth) notice.value = ''
      status.value = 'loading'
      if (!client || !session.value) {
        status.value = 'denied'
        return
      }
      if (!target) return
      const signal = controller.signal
      current = { client, session: session.value, signal }
      void read(current)
        .then((result) => {
          if (!signal.aborted) value.value = result
        })
        .catch((error) => {
          if (!signal.aborted)
            status.value =
              error instanceof Error && error.message === 'denied' ? 'denied' : courseFailure(error)
        })
    },
    { immediate: true, flush: 'sync' },
  )
  async function save(
    write: (ctx: TemplateContext, record: T) => Promise<unknown>,
    message = 'Änderung gespeichert.',
  ) {
    const ctx = current
    if (!ctx || busy.value || warning.value || value.value === undefined) return
    busy.value = true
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
  async function transfer(operation: (ctx: TemplateContext, record: T) => Promise<unknown>, failure = 'Dateiübertragung fehlgeschlagen. Bitte prüfen und erneut versuchen.') {
    const ctx = current
    if (!ctx || busy.value || warning.value || value.value === undefined) return
    busy.value = true
    transferError.value = notice.value = ''
    try {
      await operation(ctx, value.value)
    } catch (error) {
      if (!ctx.signal.aborted)
        transferError.value =
          courseFailure(error) === 'denied'
            ? 'Keine Berechtigung.'
            : failure
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }
  return { value, status, reload: () => retry.value++, busy, warning, notice, save, transfer, transferError }
}
