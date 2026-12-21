import { computed, ref, shallowRef, watch, type Ref } from 'vue'
import { usePortal } from './usePortal'
import { usePortalAuth } from './usePortalAuth'
import type { CourseDetail } from '~/lib/course-library'
import type { TemplateContext } from '~/lib/template-library'
import {
  runOperations,
  reviewRun,
  removeRun,
  runAttempt,
  templateFailure,
  type RunPlan,
  type TemplateReceipt,
  type TemplateAttempt,
} from '~/lib/template-removal'

const messages = {
  denied: 'Keine Berechtigung zum Löschen dieser Durchführung.',
  session: 'Die Sitzung ist abgelaufen. Bitte erneut anmelden.',
  changed: 'Die Vorschau ist nicht mehr gültig. Prüfe den Löschumfang erneut.',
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
  let context: TemplateContext | undefined
  let preview: AbortController | undefined
  function cancel() {
    preview?.abort()
    checking.value = ack.value = false
    plan.value = undefined
    confirmation.value = previewError.value = ''
  }
  watch(course, cancel, { flush: 'sync' })
  watch(
    [enabled, () => session.value?.access_token, retry],
    (_, __, cleanup) => {
      cancel()
      context = undefined
      attempt.value = pending.value = undefined
      notice.value = failure.value = ''
      saving.value = false
      if (!enabled.value || !client || !session.value) return
      const controller = new AbortController()
      const { signal } = controller
      context = { client, session: session.value, signal }
      cleanup(() => {
        controller.abort()
        preview?.abort()
      })
      void runOperations(context)
        .then((rows) => {
          if (!signal.aborted) pending.value = rows
        })
        .catch((error) => {
          if (!signal.aborted) failure.value = messages[templateFailure(error)]
        })
    },
    { immediate: true, flush: 'sync' },
  )
  async function review() {
    if (!context || !course.value || !allowed.value) return
    cancel()
    failure.value = notice.value = ''
    checking.value = true
    preview = new AbortController()
    const { signal } = preview
    try {
      const data = await reviewRun({ ...context, signal }, course.value.id)
      if (!signal.aborted) plan.value = data
    } catch (error) {
      if (!signal.aborted) previewError.value = messages[templateFailure(error)]
    } finally {
      if (!signal.aborted) checking.value = false
    }
  }
  async function execute(op?: TemplateReceipt) {
    const ctx = context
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
      failure.value = messages[state]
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
