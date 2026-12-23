import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadDocument } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { readBoardPage } from '~/lib/job-board'
import { jobError, jobId, readJob, type JobDetail, type JobError } from '~/lib/jobs'
import { inspectOrder, requestWithdrawal, withdrawalLabels } from '~/lib/order-inspector'
import { sessionRequest } from '~/lib/order-request'
import {
  assignmentHistory,
  orderDownload,
  ownAllocation,
  readAllocation,
  readOrderFiles,
  readOrders,
  type Allocation,
  type AssignmentEvent,
  type Order,
  type OrderFile,
} from '~/lib/orders'

export type OrderView = 'mine' | 'all'

const relatedCourseSchema = z.object({ course_id: z.uuid().nullable() })

export function useOrdersWorkspace() {
  const client = usePortal()
  const route = useRoute()
  const router = useRouter()
  const { ready, authenticated, session, permissions } = usePortalAuth()
  const config = useRuntimeConfig().public
  const month = ref<Date | null>(null)
  const query = ref('')
  const orderView = ref<OrderView>('mine')
  const userPickedView = ref(false)
  const rows = shallowRef<Order[]>([])
  const allHasMore = ref(false)
  const loadingMore = ref(false)
  const status = ref<JobError | 'loading' | undefined>('loading')
  let nextCursor: { before_at: string; before_id: string } | null = null
  const linked = computed(() => jobId(route.query.job))
  const selected = computed<Order | undefined>(() =>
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
  function setOrderView(next: OrderView) {
    if (orderView.value === next) return
    userPickedView.value = true
    choose()
    orderView.value = next
  }

  const historyOpen = ref(false)
  const historyPage = ref(0)
  const historyRows = shallowRef<AssignmentEvent[]>([])
  const historyMore = ref(false)
  const historyStatus = ref<JobError | 'loading'>()
  const historyRetry = ref(0)
  const allocation = shallowRef<Allocation>()
  const selectedJobDetail = shallowRef<JobDetail>()
  const selectedCourseRunId = ref<string | null>(null)
  const activity = shallowRef<Awaited<ReturnType<typeof inspectOrder>>>()
  const withdrawalError = ref(false)
  const receipt = ref('')
  let prior: { reason: string; key: string } | undefined

  const currentUserId = computed(() => session.value?.user.id)
  watch(
    [currentUserId, authenticated],
    ([userId], [previousUserId]) => {
      receipt.value = ''
      if (userId !== previousUserId) {
        orderView.value = 'mine'
        userPickedView.value = false
      }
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
  let listController: AbortController | undefined
  const formatter = getDateTimeFormatter('de-DE', { month: 'long', year: 'numeric' })
  const monthLabel = computed(() => (month.value ? formatter.format(month.value) : ''))
  const canManageJobs = computed(() => permissions.value.includes('jobs.manage'))
  const filtered = computed(() => {
    const term = query.value.trim().toLocaleLowerCase('de')
    if (!term) return rows.value
    return rows.value.filter(
      (row) =>
        row.title.toLocaleLowerCase('de').includes(term) ||
        row.assigned_lecturers?.some((person) => person.name.toLocaleLowerCase('de').includes(term)),
    )
  })

  function upcoming() {
    choose()
    month.value = null
  }
  function move(delta: number) {
    choose()
    const reference = month.value ?? new Date()
    month.value = new Date(reference.getFullYear(), reference.getMonth() + delta, 1)
  }

  async function loadMoreOrders() {
    if (
      orderView.value !== 'all' ||
      !allHasMore.value ||
      !nextCursor ||
      loadingMore.value ||
      !client ||
      !session.value ||
      !authenticated.value
    )
      return
    loadingMore.value = true
    const signal = listController?.signal ?? new AbortController().signal
    try {
      const page = await readBoardPage(
        { client, session: session.value, permissions: permissions.value, signal },
        {
          status: 'filled',
          limit: 100,
          before_at: nextCursor.before_at,
          before_id: nextCursor.before_id,
        },
      )
      if (signal.aborted) return
      const seen = new Set(rows.value.map((row) => row.id))
      const extra: Order[] = page.items
        .filter((item) => !seen.has(item.id))
        .map((item) => ({
          id: item.id,
          title: item.title,
          course_run_id: item.course_run_id,
          assigned_lecturers: item.assigned_lecturers,
        }))
      rows.value = [...rows.value, ...extra]
      allHasMore.value = page.has_more
      nextCursor =
        page.has_more && page.next_before_at && page.next_before_id
          ? { before_at: page.next_before_at, before_id: page.next_before_id }
          : null
    } catch {
      if (!signal.aborted) allHasMore.value = false
    } finally {
      if (!signal.aborted) loadingMore.value = false
    }
  }

  watch(
    [month, ready, authenticated, currentUserId, canManageJobs, orderView, refresh],
    async ([currentMonth, isReady, isAuthenticated, , manages, view], _, cleanup) => {
      const controller = new AbortController()
      listController = controller
      cleanup(() => controller.abort())
      historyOpen.value = false
      historyPage.value = 0
      loadingMore.value = false
      allHasMore.value = false
      nextCursor = null
      status.value = 'loading'
      rows.value = []
      // Wait for auth bootstrap before treating an empty session as denied.
      if (!isReady) return
      const currentSession = session.value
      if (!client || !currentSession || !isAuthenticated) {
        status.value = 'denied'
        return
      }
      try {
        if (view === 'all' && manages) {
          const page = await readBoardPage(
            { client, session: currentSession, permissions: permissions.value, signal: controller.signal },
            { status: 'filled', limit: 100 },
          )
          if (controller.signal.aborted) return
          rows.value = page.items.map((item) => ({
            id: item.id,
            title: item.title,
            course_run_id: item.course_run_id,
            assigned_lecturers: item.assigned_lecturers,
          }))
          allHasMore.value = page.has_more
          nextCursor =
            page.has_more && page.next_before_at && page.next_before_id
              ? { before_at: page.next_before_at, before_id: page.next_before_id }
              : null
          status.value = undefined
          return
        }
        const result = await readOrders(
          client,
          currentSession,
          permissions.value,
          currentMonth,
          controller.signal,
        )
        if (controller.signal.aborted) return
        if (view === 'mine' && manages && !userPickedView.value && !currentMonth && result.length === 0) {
          orderView.value = 'all'
          return
        }
        rows.value = result
        status.value = undefined
      } catch (error) {
        if (!controller.signal.aborted) status.value = jobError(error)
      }
    },
    { immediate: true, flush: 'sync' },
  )

  watch(
    [historyOpen, historyPage, historyRetry, currentUserId, status, orderView],
    async ([open, page, , , currentStatus, view], _, cleanup) => {
      historyRows.value = []
      historyMore.value = false
      if (view !== 'mine' || !open || currentStatus || !client || !session.value || !authenticated.value)
        return
      const controller = new AbortController()
      cleanup(() => controller.abort())
      historyStatus.value = 'loading'
      try {
        const result = await assignmentHistory(client, session.value, page, controller.signal)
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
    [selected, retry, currentUserId, orderView],
    async ([order, , , view], _, cleanup) => {
      const controller = new AbortController()
      cleanup(() => controller.abort())
      const { signal } = controller
      detailSignal = signal
      activity.value = prior = undefined
      withdrawalError.value = false
      allocation.value = undefined
      selectedJobDetail.value = undefined
      selectedCourseRunId.value = order?.course_run_id ?? null
      files.value = undefined
      detailError.value = undefined
      fileError.value = false
      pending.value = ''
      failed.value = ''
      const currentSession = session.value
      if (!client || !currentSession || !order) return
      try {
        let activeAllocation: Allocation
        if (view === 'all' && canManageJobs.value) {
          const own = await ownAllocation(client, currentSession, order.id, signal)
          if (signal.aborted) return
          if (!own) {
            const detail = await readJob(client, currentSession, order.id, signal)
            if (signal.aborted) return
            selectedJobDetail.value = detail
            const knownRunId = order.course_run_id ?? detail.course_run_id ?? null
            selectedCourseRunId.value = knownRunId
            if (!knownRunId) {
              void sessionRequest(
                client,
                currentSession,
                'job_related_navigation',
                { p_job_id: order.id },
                signal,
              )
                .then((raw) => {
                  const parsed = relatedCourseSchema.safeParse(raw)
                  if (!signal.aborted && parsed.success) {
                    selectedCourseRunId.value = parsed.data.course_id
                  }
                })
                .catch(() => {
                  // Optional link lookup must not break the order summary dialog.
                })
            }
            return
          }
          activeAllocation = own
        } else {
          const current = await readAllocation(client, currentSession, order.id, signal)
          if (signal.aborted) return
          activeAllocation = current
        }
        allocation.value = activeAllocation
        void inspectOrder({ client, session: currentSession, signal }, activeAllocation)
          .then((result) => {
            if (!signal.aborted) activity.value = result
          })
          .catch(() => {
            if (!signal.aborted) activity.value = { context: undefined, withdrawal: undefined }
          })
        const list = await readOrderFiles(client, currentSession, activeAllocation, signal)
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
    orderView,
    setOrderView,
    allHasMore,
    loadingMore,
    loadMoreOrders,
    month,
    monthLabel,
    query,
    rows,
    filtered,
    selected,
    selectedJobDetail,
    selectedCourseRunId,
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
