import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadDocument } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
import type { BoardLecturer } from '~/lib/job-board'
import { jobError, jobId, readJob, type JobDetail, type JobError } from '~/lib/jobs'
import { inspectOrder, requestWithdrawal, withdrawalLabels } from '~/lib/order-inspector'
import { sessionRequest } from '~/lib/order-request'
import { fetchPortalQuery, invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import {
  assignmentHistory,
  orderDownload,
  ownAllocation,
  readAllocation,
  readConfirmedBoardPage,
  readOrderFiles,
  readOrders,
  type Allocation,
  type AssignmentEvent,
  type Order,
  type OrderFile,
} from '~/lib/orders'

export type OrderView = 'mine' | 'all'

export interface UseOrdersWorkspaceOptions {
  defaultManagerView?: OrderView
}

const relatedCourseSchema = z.object({ course_id: z.uuid().nullable() })

export function useOrdersWorkspace(options?: UseOrdersWorkspaceOptions) {
  const client = usePortal()
  const route = useRoute()
  const router = useRouter()
  const { ready, authenticated, session, permissions } = usePortalAuth()
  const config = useRuntimeConfig().public
  const month = ref<Date | null>(null)
  const query = ref('')
  const debouncedQuery = ref('')
  const lecturerFilter = ref('all')
  const boardLecturers = shallowRef<BoardLecturer[]>([])
  const explicitOrderView = ref<OrderView>()
  const lockedInitialView = ref(Boolean(jobId(route.query.job)))
  const userPickedView = ref(false)
  const rows = shallowRef<Order[]>([])
  const allHasMore = ref(false)
  const loadingMore = ref(false)
  const loadMoreError = ref('')
  const status = ref<JobError | 'loading' | undefined>('loading')
  const refreshing = ref(false)
  const listError = ref('')
  let activeListScope = ''
  let nextCursor: { before_at: string; before_id: string } | null = null
  let searchTimer: ReturnType<typeof setTimeout> | undefined
  onScopeDispose(() => {
    if (searchTimer) clearTimeout(searchTimer)
  })
  watch(query, (term) => {
    if (searchTimer) clearTimeout(searchTimer)
    const normalized = term.trim()
    if (!normalized) {
      debouncedQuery.value = ''
      return
    }
    searchTimer = setTimeout(() => {
      debouncedQuery.value = normalized
    }, 250)
  })
  const linked = computed(() => jobId(route.query.job))
  const selectedJobDetail = shallowRef<JobDetail>()
  const selected = computed<Order | undefined>(() => {
    if (status.value || !linked.value) return undefined
    const matched = rows.value.find((row) => row.id === linked.value)
    if (matched) return matched
    const detailTitle =
      selectedJobDetail.value?.id === linked.value ? selectedJobDetail.value.title : undefined
    return {
      id: linked.value,
      title: detailTitle || 'Bestätigter Auftrag',
    }
  })
  function choose(id?: string) {
    void router.replace({ query: { ...route.query, job: id } })
  }
  const canManageJobs = computed(() => permissions.value.includes('jobs.manage'))
  const orderView = computed<OrderView>(() => {
    if (explicitOrderView.value) return explicitOrderView.value
    if (
      options?.defaultManagerView === 'all' &&
      !lockedInitialView.value &&
      ready.value &&
      authenticated.value &&
      canManageJobs.value
    ) {
      return 'all'
    }
    return 'mine'
  })
  function setOrderView(next: OrderView) {
    if (orderView.value === next) return
    userPickedView.value = true
    choose()
    explicitOrderView.value = next
  }

  const historyOpen = ref(false)
  const historyPage = ref(0)
  const historyRows = shallowRef<AssignmentEvent[]>([])
  const historyMore = ref(false)
  const historyStatus = ref<JobError | 'loading'>()
  const historyRetry = ref(0)
  const allocation = shallowRef<Allocation>()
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
        explicitOrderView.value = undefined
        lockedInitialView.value = Boolean(jobId(route.query.job))
        userPickedView.value = false
        lecturerFilter.value = 'all'
        boardLecturers.value = []
        debouncedQuery.value = ''
        activeListScope = ''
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
  const allFilterKey = computed(() =>
    orderView.value === 'all' ? JSON.stringify([debouncedQuery.value, lecturerFilter.value]) : '',
  )
  const filtered = computed(() => {
    const term = query.value.trim().toLocaleLowerCase('de')
    const lecturer = orderView.value === 'all' ? lecturerFilter.value : 'all'
    return rows.value.filter((row) => {
      const matchesLecturer =
        lecturer === 'all' || Boolean(row.assigned_lecturers?.some((person) => person.id === lecturer))
      if (!matchesLecturer) return false
      if (!term) return true
      return (
        row.title.toLocaleLowerCase('de').includes(term) ||
        Boolean(row.assigned_lecturers?.some((person) => person.name.toLocaleLowerCase('de').includes(term)))
      )
    })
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
    loadMoreError.value = ''
    const signal = listController?.signal ?? new AbortController().signal
    try {
      const page = await readConfirmedBoardPage(
        client,
        session.value,
        permissions.value,
        {
          limit: 100,
          before_at: nextCursor.before_at,
          before_id: nextCursor.before_id,
          search: debouncedQuery.value || null,
          lecturer_id: lecturerFilter.value === 'all' ? null : lecturerFilter.value,
        },
        signal,
      )
      if (signal.aborted) return
      const seen = new Set(rows.value.map((row) => row.id))
      const extra: Order[] = page.items.filter((item) => !seen.has(item.id))
      rows.value = [...rows.value, ...extra]
      allHasMore.value = page.has_more
      nextCursor =
        page.has_more && page.next_before_at && page.next_before_id
          ? { before_at: page.next_before_at, before_id: page.next_before_id }
          : null
    } catch {
      if (!signal.aborted) {
        loadMoreError.value = 'Weitere bestätigte Aufträge konnten nicht geladen werden.'
      }
    } finally {
      if (!signal.aborted) loadingMore.value = false
    }
  }

  watch(
    [month, ready, authenticated, currentUserId, canManageJobs, orderView, allFilterKey, refresh],
    async (
      [currentMonth, isReady, isAuthenticated, userId, manages, view, filterKey, currentRefresh],
      previousValues,
      cleanup,
    ) => {
      const controller = new AbortController()
      listController = controller
      cleanup(() => controller.abort())
      const monthKey = currentMonth
        ? `${currentMonth.getFullYear()}-${currentMonth.getMonth() + 1}`
        : 'upcoming'
      const scopeKey = JSON.stringify([userId ?? '', manages, view, monthKey])
      const sameScope = previousValues !== undefined && activeListScope === scopeKey && rows.value.length > 0
      const manualRefresh = previousValues !== undefined && previousValues[7] !== currentRefresh
      activeListScope = scopeKey
      historyOpen.value = false
      historyPage.value = 0
      loadingMore.value = false
      loadMoreError.value = ''
      listError.value = ''
      if (!sameScope) {
        allHasMore.value = false
        nextCursor = null
        status.value = 'loading'
        refreshing.value = false
        rows.value = []
      } else {
        refreshing.value = true
      }
      const keepLecturers =
        previousValues !== undefined &&
        previousValues[3] === userId &&
        previousValues[5] === 'all' &&
        view === 'all'
      if (!keepLecturers && view !== 'all') boardLecturers.value = []
      // Wait for auth bootstrap before treating an empty session as denied.
      if (!isReady) return
      const currentSession = session.value
      if (!client || !currentSession || !isAuthenticated) {
        rows.value = []
        status.value = 'denied'
        refreshing.value = false
        return
      }
      try {
        if (view === 'all' && manages) {
          const page = await fetchPortalQuery(
            {
              userId: currentSession.user.id,
              key: `orders:all:${filterKey}`,
              ttlMs: 15_000,
              force: manualRefresh,
              signal: controller.signal,
            },
            (signal) =>
              readConfirmedBoardPage(
                client,
                currentSession,
                permissions.value,
                {
                  limit: 100,
                  search: debouncedQuery.value || null,
                  lecturer_id: lecturerFilter.value === 'all' ? null : lecturerFilter.value,
                },
                signal,
              ),
          )
          if (controller.signal.aborted) return
          rows.value = page.items
          if (page.lecturers.length || !keepLecturers) boardLecturers.value = page.lecturers
          allHasMore.value = page.has_more
          nextCursor =
            page.has_more && page.next_before_at && page.next_before_id
              ? { before_at: page.next_before_at, before_id: page.next_before_id }
              : null
          status.value = undefined
          return
        }
        const result = await fetchPortalQuery(
          {
            userId: currentSession.user.id,
            key: `orders:mine:${monthKey}`,
            ttlMs: 15_000,
            force: manualRefresh,
            signal: controller.signal,
          },
          (signal) => readOrders(client, currentSession, permissions.value, currentMonth, signal),
        )
        if (controller.signal.aborted) return
        if (view === 'mine' && manages && !userPickedView.value && !currentMonth && result.length === 0) {
          explicitOrderView.value = 'all'
          return
        }
        rows.value = result
        status.value = undefined
      } catch (error) {
        if (!controller.signal.aborted) {
          if (view === 'mine' && manages && jobError(error) === 'denied') {
            explicitOrderView.value = 'all'
            return
          }
          if (sameScope) {
            listError.value = 'Aktualisierung fehlgeschlagen. Bestehende Aufträge bleiben sichtbar.'
          } else {
            status.value = jobError(error)
          }
        }
      } finally {
        if (!controller.signal.aborted) refreshing.value = false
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

  async function loadJobDetailFallback(
    currentSession: NonNullable<typeof session.value>,
    order: Order,
    signal: AbortSignal,
  ) {
    if (!client) return
    const detail = await readJob(client, currentSession, order.id, signal)
    if (signal.aborted) return
    selectedJobDetail.value = detail
    const knownRunId = order.course_run_id ?? detail.course_run_id ?? null
    selectedCourseRunId.value = knownRunId
    if (!knownRunId) {
      void sessionRequest(client, currentSession, 'job_related_navigation', { p_job_id: order.id }, signal)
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
  }

  watch(
    [linked, retry, currentUserId, orderView, ready],
    async ([orderId, , userId, view, isReady], prev, cleanup) => {
      const controller = new AbortController()
      cleanup(() => controller.abort())
      const { signal } = controller
      detailSignal = signal
      const isRetryOnly =
        prev !== undefined &&
        prev[0] === orderId &&
        prev[2] === userId &&
        prev[3] === view &&
        prev[4] === isReady &&
        Boolean(allocation.value || selectedJobDetail.value)
      if (!isRetryOnly) {
        activity.value = prior = undefined
        withdrawalError.value = false
        allocation.value = undefined
        selectedJobDetail.value = undefined
        files.value = undefined
      }
      const order = orderId
        ? (rows.value.find((row) => row.id === orderId) ?? { id: orderId, title: 'Bestätigter Auftrag' })
        : undefined
      if (!isRetryOnly) selectedCourseRunId.value = order?.course_run_id ?? null
      detailError.value = undefined
      fileError.value = false
      pending.value = ''
      failed.value = ''
      if (!isReady) return
      const currentSession = session.value
      if (!client || !currentSession || !order) return
      try {
        let activeAllocation: Allocation
        if (view === 'all' && canManageJobs.value) {
          const own = await ownAllocation(client, currentSession, order.id, signal)
          if (signal.aborted) return
          if (!own) {
            allocation.value = undefined
            await loadJobDetailFallback(currentSession, order, signal)
            return
          }
          activeAllocation = own
        } else {
          try {
            const current = await readAllocation(client, currentSession, order.id, signal)
            if (signal.aborted) return
            activeAllocation = current
          } catch (error) {
            if (signal.aborted) return
            if (canManageJobs.value) {
              allocation.value = undefined
              await loadJobDetailFallback(currentSession, order, signal)
              return
            }
            throw error
          }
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
        if (allocation.value && !isRetryOnly) fileError.value = true
        else if (allocation.value && isRetryOnly && jobError(error) !== 'denied') fileError.value = true
        else {
          allocation.value = undefined
          selectedJobDetail.value = undefined
          detailError.value = jobError(error)
        }
      }
    },
    { immediate: true, flush: 'sync' },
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
    if (prior?.reason !== reason) prior = { reason, key: safeRandomUuid() }
    try {
      const result = await requestWithdrawal(
        { client, session: session.value, signal },
        current,
        capability,
        reason,
        prior.key,
      )
      if (signal.aborted) return
      invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:', 'course-')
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
    loadMoreError,
    loadMoreOrders,
    boardLecturers,
    lecturerFilter,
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
    refreshing,
    listError,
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
