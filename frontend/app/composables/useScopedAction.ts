import { shallowRef, watch, ref } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import type { ScopedRpc, RequestContext } from '~/lib/scoped-rpc'
import { createScopedSessionRpc } from '~/lib/order-request'
import { accessDenied } from '~/lib/scoped-rpc'
import { invalidateDomainQueries } from '~/lib/query-client'
import { withReadRetry } from '~/lib/read-retry'
import { retries } from '~/lib/request-key'
export function useScopedAction<T>(
  scope: () => string | undefined,
  load: (request: ScopedRpc, ctx: RequestContext) => Promise<T>,
) {
  const client = usePortal()
  const { authenticated, session, permissions } = usePortalAuth()
  const busy = ref(false),
    retry = ref(0),
    error = ref(''),
    state = ref<'denied' | 'unavailable' | 'loading'>('loading')
  const data = shallowRef<T>()
  let request: ScopedRpc | undefined,
    key = retries(),
    previousTarget: string | undefined,
    previousUserId = ''
  watch(
    [scope, authenticated, () => session.value?.user.id, () => JSON.stringify(permissions.value), retry],
    async ([target, , userId], _, cleanup) => {
      const actor = session.value
      const sameEntry =
        Boolean(target) &&
        Boolean(userId) &&
        target === previousTarget &&
        userId === previousUserId &&
        data.value !== undefined
      previousTarget = target
      previousUserId = userId ?? ''
      busy.value = false
      error.value = ''
      state.value = 'loading'
      if (!sameEntry) data.value = undefined
      request = undefined
      key = retries()
      if (!target) return
      if (!actor || !authenticated.value || !client) {
        data.value = undefined
        state.value = 'denied'
        return
      }
      const controller = new AbortController()
      const { signal } = controller
      cleanup(() => controller.abort())
      const scoped = createScopedSessionRpc(client, actor, signal)
      request = scoped
      try {
        const value = await withReadRetry(
          () => load(scoped, { client, session: actor, signal, permissions: permissions.value }),
          { signal },
        )
        if (!signal.aborted) data.value = value
      } catch (reason) {
        if (!signal.aborted) {
          if (accessDenied(reason)) {
            data.value = undefined
            state.value = 'denied'
          } else if (data.value === undefined) {
            state.value = 'unavailable'
          }
        }
      }
    },
    { immediate: true, flush: 'sync' },
  )
  async function run<R>(
    operation: (request: ScopedRpc, current: T, key: ReturnType<typeof retries>) => Promise<R>,
    done: (result: R) => void,
    options?: { invalidate?: readonly string[] },
  ) {
    const rpc = request,
      current = data.value
    if (!rpc || busy.value || current === undefined) return
    busy.value = true
    error.value = ''
    try {
      const result = await operation(rpc, current, key)
      if (request === rpc) {
        key = retries()
        if (options?.invalidate?.length) {
          invalidateDomainQueries(...options.invalidate)
        }
        done(result)
      }
    } catch (reason) {
      if (request !== rpc) return
      if (accessDenied(reason)) {
        data.value = undefined
        state.value = 'denied'
        request = undefined
        busy.value = false
      } else error.value = actionError(reason)
    } finally {
      if (request === rpc) busy.value = false
    }
  }
  return { busy, retry, error, state, data, run }
}

function actionError(reason: unknown): string {
  const code = typeof reason === 'object' && reason !== null && 'code' in reason ? String(reason.code) : ''
  const message =
    reason instanceof Error
      ? reason.message
      : typeof reason === 'object' && reason !== null && 'message' in reason
        ? String(reason.message)
        : ''
  if (/invoiced|rechnung/i.test(message)) {
    return 'Für diese Zuweisung bestehen bereits Rechnungen. Bitte zuerst die Finanzprüfung abschließen.'
  }
  if (code === '409' || code === '40001' || code === 'PT409') {
    return 'Der Stand hat sich inzwischen geändert. Bitte neu laden und erneut prüfen.'
  }
  if (code === '22023') {
    return 'Die Aktion ist für den aktuellen Status oder Zeitraum nicht zulässig. Bitte Eingaben und Status prüfen.'
  }
  return 'Aktion nicht bestätigt. Bitte Eingaben und aktuellen Stand prüfen.'
}
