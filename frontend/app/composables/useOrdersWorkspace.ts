import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadDocument } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { jobError, jobId, type JobError } from '~/lib/jobs'
import { inspectOrder, requestWithdrawal, withdrawalLabels } from '~/lib/order-inspector'
import {
  assignmentHistory,
  orderDownload,
  readAllocation,
  readOrderFiles,
  readOrders,
  type Allocation,
  type AssignmentEvent,
  type Order,
  type OrderFile,
} from '~/lib/orders'

export function useOrdersWorkspace() {
  const client = usePortal()
  const route = useRoute()
  const router = useRouter()
  const { authenticated, session, permissions } = usePortalAuth()
  const config = useRuntimeConfig().public
  const month = ref<Date | null>(null)
  const query = ref('')
  const rows = shallowRef<Order[]>([])
  const status = ref<JobError | 'loading'>()
  const linked = computed(() => jobId(route.query.job))
  const selected = computed(() =>
    !status.value && linked.value
      ? (rows.value.find((row) => row.id === linked.value) ?? {
          id: linked.value,
          title: 'Bestätigter Auftrag',
        })
      : undefined,
  )
  function choose(id?: string) {
    void router.replace({ query: { ...route.query, job: id } })
  }

  const historyOpen = ref(false)
  const historyPage = ref(0)
  const historyRows = shallowRef<AssignmentEvent[]>([])
  const historyMore = ref(false)
  const historyStatus = ref<JobError | 'loading'>()
  const historyRetry = ref(0)
  const allocation = shallowRef<Allocation>()
  const activity = shallowRef<Awaited<ReturnType<typeof inspectOrder>>>()
  const withdrawalError = ref(false)
  const receipt = ref('')
  let prior: { reason: string; key: string } | undefined

  watch(
    [session, authenticated],
    () => {
      receipt.value = ''
    },
    { flush: 'sync' },
  )

  const files = shallowRef<OrderFile[]>()
  const refresh = ref(0)
  const retry = ref(0)
  const detailError = ref<JobError>()
  const fileError = ref(false)
  const pending = ref('')
  const failed = ref('')
  let detailSignal: AbortSignal | undefined
  const formatter = getDateTimeFormatter('de-DE', { month: 'long', year: 'numeric' })
  const monthLabel = computed(() => (month.value ? formatter.format(month.value) : ''))
  const canManageJobs = computed(() => permissions.value.includes('jobs.manage'))
  const currentUserId = computed(() => session.value?.user.id)
  const filtered = computed(() =>
    rows.value.filter((row) =>
      row.title.toLocaleLowerCase('de').includes(query.value.trim().toLocaleLowerCase('de')),
    ),
  )

  function upcoming() {
    choose()
    month.value = null
  }
  function move(delta: number) {
    choose()
    const reference = month.value ?? new Date()
    month.value = new Date(reference.getFullYear(), reference.getMonth() + delta, 1)
  }

  watch(
    [month, authenticated, session, canManageJobs, refresh],
    async (_, __, cleanup) => {
      const controller = new AbortController()
      cleanup(() => controller.abort())
      historyOpen.value = false
      historyPage.value = 0
      status.value = 'loading'
      rows.value = []
      if (!client || !session.value || !authenticated.value) {
        status.value = 'denied'
        return
      }
      try {
        const result = await readOrders(
          client,
          session.value,
          permissions.value,
          month.value,
          controller.signal,
        )
        if (controller.signal.aborted) return
        rows.value = result
        status.value = undefined
      } catch (error) {
        if (!controller.signal.aborted) status.value = jobError(error)
      }
    },
    { immediate: true, flush: 'sync' },
  )

  watch(
    [historyOpen, historyPage, historyRetry, session, status],
    async (_, __, cleanup) => {
      historyRows.value = []
      historyMore.value = false
      if (!historyOpen.value || status.value || !client || !session.value || !authenticated.value) return
      const controller = new AbortController()
      cleanup(() => controller.abort())
      historyStatus.value = 'loading'
      try {
        const result = await assignmentHistory(client, session.value, historyPage.value, controller.signal)
        if (controller.signal.aborted) return
        historyRows.value = result.events
        historyMore.value = result.more
        historyStatus.value = undefined
      } catch (error) {
        if (!controller.signal.aborted) historyStatus.value = jobError(error)
      }
    },
    { flush: 'sync' },
  )

  watch(
    [selected, retry],
    async ([order], _, cleanup) => {
      const controller = new AbortController()
      cleanup(() => controller.abort())
      const { signal } = controller
      detailSignal = signal
      activity.value = prior = undefined
      withdrawalError.value = false
      allocation.value = undefined
      files.value = undefined
      detailError.value = undefined
      fileError.value = false
      pending.value = ''
      failed.value = ''
      if (!client || !session.value || !order) return
      try {
        const current = await readAllocation(client, session.value, order.id, signal)
        if (signal.aborted) return
        allocation.value = current
        void inspectOrder({ client, session: session.value, signal }, current)
          .then((result) => {
            if (!signal.aborted) activity.value = result
          })
          .catch(() => {
            if (!signal.aborted) activity.value = { context: undefined, withdrawal: undefined }
          })
        const list = await readOrderFiles(client, session.value, current, signal)
        if (!signal.aborted) files.value = list
      } catch (error) {
        if (signal.aborted) return
        if (allocation.value) fileError.value = true
        else detailError.value = jobError(error)
      }
    },
    { flush: 'sync' },
  )

  async function withdraw(reason: string) {
    const signal = detailSignal
    const current = allocation.value
    const capability = activity.value?.withdrawal?.capability
    if (
      !client ||
      !authenticated.value ||
      !session.value ||
      !signal ||
      signal.aborted ||
      pending.value ||
      !current ||
      !capability
    )
      return
    pending.value = 'withdraw'
    withdrawalError.value = false
    if (prior?.reason !== reason) prior = { reason, key: crypto.randomUUID() }
    try {
      const result = await requestWithdrawal(
        { client, session: session.value, signal },
        current,
        capability,
        reason,
        prior.key,
      )
      if (signal.aborted) return
      receipt.value = 'Rückgabe · ' + withdrawalLabels[result.status]
      await router.replace({ query: { ...route.query, job: undefined } })
      refresh.value++
    } catch {
      if (!signal.aborted) withdrawalError.value = true
    } finally {
      if (!signal.aborted) pending.value = ''
    }
  }

  async function download(file: OrderFile) {
    const signal = detailSignal
    if (
      !client ||
      !session.value ||
      !allocation.value ||
      !signal ||
      signal.aborted ||
      pending.value ||
      !files.value?.includes(file)
    )
      return
    pending.value = file.id
    failed.value = ''
    try {
      const current = await readAllocation(client, session.value, allocation.value.job_id, signal)
      if (signal.aborted) return
      if (current.id !== allocation.value?.id) throw new Error('order_changed')
      await downloadDocument({
        client,
        session: session.value,
        config,
        signal,
        ...orderDownload(current, file, session.value.user.id),
      })
    } catch {
      if (!signal.aborted) failed.value = file.id
    } finally {
      if (!signal.aborted) pending.value = ''
    }
  }

  return {
    month,
    monthLabel,
    query,
    rows,
    filtered,
    selected,
    historyOpen,
    historyPage,
    historyRows,
    historyMore,
    historyStatus,
    historyRetry,
    allocation,
    activity,
    withdrawalError,
    receipt,
    files,
    refresh,
    retry,
    status,
    detailError,
    fileError,
    pending,
    failed,
    canManageJobs,
    currentUserId,
    choose,
    upcoming,
    move,
    withdraw,
    download,
  }
}
