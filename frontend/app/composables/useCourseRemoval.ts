import { computed, ref, shallowRef, watch, type Ref } from 'vue'
import { z } from 'zod'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import type { CourseDetail } from '~/lib/course-library'
import {
  deletionAccess,
  deletionReceiptSchema,
  deletionRequest,
  formatDeletionFailure,
  type DeletionFailure,
} from '~/lib/entity-removal'
import type { TemplateContext } from '~/lib/template-library'
import {
  mayDeleteRun,
  reviewRun,
  removeRun,
  runAttempt,
  templateFailure,
  type RunPlan,
  type TemplateReceipt,
  type TemplateAttempt,
} from '~/lib/template-removal'

const operationsResponseSchema = z.object({ items: z.array(deletionReceiptSchema) })

async function loadRunOperations(ctx: TemplateContext): Promise<TemplateReceipt[] | undefined> {
  const access = await deletionAccess(ctx)
  if (ctx.signal.aborted) return undefined
  if (!mayDeleteRun(access)) return undefined
  const data = await deletionRequest(ctx, 'operations')
  if (ctx.signal.aborted) return undefined
  return operationsResponseSchema
    .parse(data)
    .items.filter((item) => item.kind === 'course_run' && item.status !== 'completed')
}

const messages: Record<DeletionFailure, string> = {
  denied: 'Keine Berechtigung zum Löschen dieser Durchführung.',
  session: 'Die Sitzung ist abgelaufen. Bitte erneut anmelden.',
  changed: 'Die Vorschau ist nicht mehr gültig. Prüfe den Löschumfang erneut.',
  misconfigured:
    'Der Löschdienst ist falsch konfiguriert oder der Endpunkt wurde nicht gefunden (HTTP 404/405).',
  invalid_response: 'Die Antwort des Löschdienstes entspricht nicht dem erwarteten Format.',
  unavailable: 'Der Löschdienst ist zurzeit nicht erreichbar.',
}
export function useCourseRemoval(
  enabled: Ref<boolean>,
  course: Ref<CourseDetail | undefined>,
  refresh: (target: string) => void,
) {
  const client = usePortal()
  const { session } = usePortalAuth()
  const pending = shallowRef<TemplateReceipt[]>()
  const attempt = shallowRef<TemplateAttempt>()
  const plan = shallowRef<RunPlan>()
  const checking = ref(false)
  const ack = ref(false)
  const confirmation = ref('')
  const saving = ref(false)
  const failure = ref('')
  const notice = ref('')
  const previewError = ref('')
  const retry = ref(0)
  const reviewing = computed(() => !!plan.value || checking.value || !!previewError.value)
  const allowed = computed(
    () =>
      !!course.value &&
      !saving.value &&
      !attempt.value &&
      !!pending.value &&
      !pending.value.some((op) => op.id === course.value?.id),
  )
  const loading = ref(false)
  let context: TemplateContext | undefined
  let preview: AbortController | undefined
  function currentContext(): TemplateContext | undefined {
    const active = session.value
    if (!context || !active || active.user.id !== context.session.user.id) return undefined
    return { ...context, session: active }
  }
  function cancel() {
    preview?.abort()
    checking.value = ack.value = false
    plan.value = undefined
    confirmation.value = previewError.value = ''
  }
  watch(course, cancel, { flush: 'sync' })
  watch(
    [enabled, () => session.value?.user.id, retry],
    ([isEnabled, userId, currentRetry], previousValues, cleanup) => {
      cancel()
      context = undefined
      attempt.value = pending.value = undefined
      notice.value = failure.value = ''
      saving.value = false
      loading.value = false
      if (!isEnabled || !client || !session.value) return
      const controller = new AbortController()
      const { signal } = controller
      context = { client, session: session.value, signal }
      const isRetry =
        previousValues !== undefined &&
        previousValues[0] === isEnabled &&
        previousValues[1] === userId &&
        previousValues[2] !== currentRetry
      loading.value = true
      cleanup(() => {
        controller.abort()
        preview?.abort()
      })
      void loadRunOperations(context)
        .then((rows) => {
          if (!signal.aborted) pending.value = rows
        })
        .catch((error) => {
          if (!signal.aborted && isRetry) failure.value = formatDeletionFailure(error, messages)
        })
        .finally(() => {
          if (!signal.aborted) loading.value = false
        })
    },
    { immediate: true, flush: 'sync' },
  )
  async function review() {
    const ctx = currentContext()
    if (!ctx || !course.value || !allowed.value) return
    cancel()
    failure.value = notice.value = ''
    checking.value = true
    preview = new AbortController()
    const { signal } = preview
    try {
      const data = await reviewRun({ ...ctx, signal }, course.value.id)
      if (!signal.aborted) plan.value = data
    } catch (error) {
      if (!signal.aborted) previewError.value = formatDeletionFailure(error, messages)
    } finally {
      if (!signal.aborted) checking.value = false
    }
  }
  async function execute(op?: TemplateReceipt) {
    const ctx = currentContext()
    const action = op ?? attempt.value
    if (
      !ctx ||
      !action ||
      saving.value ||
      !pending.value ||
      (op && (attempt.value || !pending.value.includes(op)))
    )
      return
    notice.value = failure.value = ''
    saving.value = true
    cancel()
    try {
      const receipt = await removeRun(ctx, action)
      if (ctx.signal.aborted) return
      attempt.value = undefined
      pending.value = pending.value.filter((old) => old.operation_id !== receipt.operation_id)
      if (receipt.status === 'completed') notice.value = 'Durchführung gelöscht.'
      else pending.value = [receipt, ...pending.value]
      refresh(receipt.id)
    } catch (error) {
      if (ctx.signal.aborted) return
      const state = templateFailure(error)
      if (state !== 'unavailable') attempt.value = undefined
      failure.value = formatDeletionFailure(error, messages)
    } finally {
      if (!ctx.signal.aborted) saving.value = false
    }
  }
  function confirm() {
    if (!course.value || !plan.value || !allowed.value) return
    try {
      attempt.value = runAttempt(plan.value, course.value.id, ack.value, confirmation.value)
    } catch {
      previewError.value = messages.changed
      return
    }
    void execute()
  }
  return {
    pending,
    attempt,
    plan,
    loading,
    checking,
    ack,
    confirmation,
    saving,
    failure,
    notice,
    previewError,
    retry,
    reviewing,
    allowed,
    cancel,
    review,
    confirm,
    execute,
  }
}
