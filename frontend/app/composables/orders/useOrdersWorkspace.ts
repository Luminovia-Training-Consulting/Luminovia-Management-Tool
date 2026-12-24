import { useRoute } from '#app'
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRouter } from 'vue-router'
import { z } from 'zod'
import { calendarFile } from '../../../shared/calendar/ical'
import type { ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import { useInstallation } from '~/composables/useInstallation'
import { useOrdersWorkspace } from '~/composables/useOrdersWorkspace'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { loadJobSubstitutions, type JobSubstitution } from '~/lib/job-substitutions'
import { jobCustomer, jobError, jobTime, readJob, type JobDetail, type JobError } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries } from '~/lib/query-client'

export type OrderSortBy = 'default' | 'title-asc' | 'title-desc' | 'lecturer'
export interface OrderFilterPill {
  key: string
  label: string
  clear: () => void
}
export interface SubstitutionCandidate {
  id: string
  display_name: string
}

const MAX_EXPORT_HYDRATE = 200
const candidateListSchema = z.array(z.object({ id: z.uuid(), display_name: z.string() })).max(50)
const respondResultSchema = z.object({ status: z.string(), claim_id: z.uuid().optional() })
const respondStatusLabels: Record<string, string> = {
  confirmed: 'Vertretung angenommen und übertragen.',
  accepted: 'Vertretung bereits angenommen.',
  declined: 'Vertretungsanfrage abgelehnt.',
  withdrawn: 'Vertretungsanfrage zurückgezogen.',
  expired: 'Die Anfrage ist bereits abgelaufen.',
  conflict: 'Terminkonflikt beim Übernehmen. Bitte den Kalender prüfen.',
  not_eligible: 'Voraussetzungen für diese Vertretung sind nicht erfüllt.',
  prerequisite_missing: 'Erforderliche Voraussetzungen fehlen.',
  terms_changed: 'Die Konditionen wurden geändert. Bitte neu laden.',
  financial_review: 'Finanzielle Prüfung erforderlich.',
  unavailable: 'Die Anfrage ist nicht mehr verfügbar.',
  idempotency_conflict: 'Anfrage wurde bereits verarbeitet.',
}

function summarizeJobHours(detail: JobDetail): string {
  if (!detail.job_sessions.length) return ''
  const totalMs = detail.job_sessions.reduce((sum, slot) => {
    const start = Date.parse(slot.starts_at)
    const end = Date.parse(slot.ends_at)
    return Number.isFinite(start) && Number.isFinite(end) && end > start ? sum + (end - start) : sum
  }, 0)
  if (totalMs <= 0) return ''
  return (Math.round((totalMs / 3_600_000) * 100) / 100).toString()
}

/** Coordinates orders list state, sorting, multi-select exports, edits/deletions, and substitutions. */
export function useOrdersWorkspaceController() {
  const { capabilities } = useInstallation()
  const client = usePortal()
  const route = useRoute()
  const { session, permissions } = usePortalAuth()
  const localZone = Intl.DateTimeFormat().resolvedOptions().timeZone
  const sickDayNotice = ref('')
  const pricesNotice = ref('')
  const substitutionsOpen = ref(false)
  const substitutions = shallowRef<JobSubstitution[]>([])
  const substitutionsState = ref<JobError | 'loading'>()
  const substitutionsLoaded = ref(false)
  const pendingSubstitutionsCount = computed(
    () => substitutions.value.filter((item) => item.status === 'pending' && item.can_accept).length,
  )
  const substitutionActingId = ref('')
  const substitutionNotice = ref('')
  const substitutionError = ref('')
  const csvBusy = ref(false)
  const csvNotice = ref('')
  const icsBusy = ref(false)
  const substitutionRequestKeys = new Map<string, string>()
  let substitutionsController: AbortController | undefined
  let substitutionActionController: AbortController | undefined
  let candidateController: AbortController | undefined
  let deletionAccessController: AbortController | undefined
  let csvController: AbortController | undefined
  let icsController: AbortController | undefined

  const acceptTarget = shallowRef<JobSubstitution>()
  const acceptTerms = ref(false)
  const proposeOpen = ref(false)
  const proposeSearch = ref('')
  const proposeCandidates = shallowRef<SubstitutionCandidate[]>([])
  const proposeCandidatesLoading = ref(false)
  const proposeCandidatesSearched = ref(false)
  const proposeSelectedUserId = ref('')
  const proposeReason = ref('')
  const proposeBusy = ref(false)
  const proposeError = ref('')
  let proposeRequestKey = ''
  let proposeSearchTimer: ReturnType<typeof setTimeout> | undefined

  onScopeDispose(() => {
    substitutionsController?.abort()
    substitutionActionController?.abort()
    candidateController?.abort()
    deletionAccessController?.abort()
    csvController?.abort()
    icsController?.abort()
    if (proposeSearchTimer) clearTimeout(proposeSearchTimer)
  })

  watch(proposeSearch, () => {
    if (!proposeOpen.value) return
    if (proposeSearchTimer) clearTimeout(proposeSearchTimer)
    proposeSearchTimer = setTimeout(() => {
      void searchCandidates()
    }, 250)
  })

  watch(proposeOpen, (open) => {
    if (!open && proposeSearchTimer) {
      clearTimeout(proposeSearchTimer)
      proposeSearchTimer = undefined
    }
  })

  async function loadSubstitutions() {
    const actor = session.value
    substitutionsController?.abort()
    if (!client || !actor) {
      substitutions.value = []
      substitutionsState.value = 'denied'
      substitutionsLoaded.value = false
      return
    }
    const controller = new AbortController()
    substitutionsController = controller
    substitutionsState.value = 'loading'
    try {
      const items = await loadJobSubstitutions(client, actor, controller.signal, null)
      if (controller.signal.aborted) return
      substitutions.value = items
      substitutionsLoaded.value = true
      substitutionsState.value = undefined
    } catch (error) {
      if (controller.signal.aborted) return
      substitutionsState.value = jobError(error)
    }
  }

  const deletionScopeController = new AbortController()
  onScopeDispose(() => deletionScopeController.abort())
  const directEditTarget = shallowRef<{ id: string; title: string }>()
  const deleteTarget = shallowRef<{ id: string; title: string }>()
  const hasJobDeleteAccess = ref(false)
  const deletionCtx = computed<DeletionContext | undefined>(() => {
    const activeSession = session.value
    if (!client || !activeSession) return undefined
    return { client, session: activeSession, signal: deletionScopeController.signal }
  })

  function openDirectEdit(id: string, title?: string) {
    if (!canManageJobs.value) return
    directEditTarget.value = { id, title: title ?? '' }
  }

  function openDeleteOrder(id: string, title?: string) {
    if (!canManageJobs.value || !hasJobDeleteAccess.value) return
    deleteTarget.value = { id, title: title ?? '' }
  }

  function onDirectEditSaved() {
    directEditTarget.value = undefined
    invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:', 'course-')
    refresh.value++
    retry.value++
  }

  function onOrderDeleted() {
    deleteTarget.value = undefined
    choose()
    invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:', 'course-')
    refresh.value++
    retry.value++
  }

  const defaultedManagerView = ref(false)
  watch(
    () => session.value?.user.id,
    (userId, previousUserId) => {
      if (userId === previousUserId) return
      substitutionsController?.abort()
      substitutionActionController?.abort()
      candidateController?.abort()
      deletionAccessController?.abort()
      csvController?.abort()
      icsController?.abort()
      csvNotice.value = ''
      substitutionRequestKeys.clear()
      substitutions.value = []
      substitutionsLoaded.value = false
      substitutionsState.value = undefined
      substitutionNotice.value = ''
      substitutionError.value = ''
      acceptTarget.value = undefined
      proposeOpen.value = false
      directEditTarget.value = undefined
      deleteTarget.value = undefined
      defaultedManagerView.value = false
      if (userId) void loadSubstitutions()
    },
    { immediate: true, flush: 'sync' },
  )

  watch(substitutionsOpen, (open) => {
    if (open && !substitutionsLoaded.value && substitutionsState.value !== 'loading') {
      void loadSubstitutions()
    }
  })

  const router = useRouter()

  const {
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
  } = useOrdersWorkspace()

  watch(
    [canManageJobs, currentUserId],
    ([manages, uid]) => {
      if (manages && uid && !defaultedManagerView.value && !route.query.job) {
        defaultedManagerView.value = true
        setOrderView('all')
      }
    },
    { immediate: true },
  )

  watch(
    [currentUserId, canManageJobs, () => capabilities.value?.edition === 'internal'],
    async ([uid, manages, isInternal]) => {
      deletionAccessController?.abort()
      hasJobDeleteAccess.value = false
      const activeSession = session.value
      if (!uid || !manages || !isInternal || !client || !activeSession) return
      const controller = new AbortController()
      deletionAccessController = controller
      try {
        const access = await deletionAccess({ client, session: activeSession, signal: controller.signal })
        if (!controller.signal.aborted) hasJobDeleteAccess.value = access.kinds.includes('job')
      } catch {
        if (!controller.signal.aborted) hasJobDeleteAccess.value = false
      }
    },
    { immediate: true },
  )

  const sortBy = ref<OrderSortBy>('default')
  const selectMode = ref(false)
  const selectedOrderIds = shallowRef<string[]>([])
  const lastSelectedOrderId = ref('')
  watch(selectMode, (enabled) => {
    if (!enabled) clearOrderSelection()
  })

  const sortedOrders = computed(() => {
    const list = [...filtered.value]
    if (sortBy.value === 'title-asc') {
      list.sort((a, b) => a.title.localeCompare(b.title, 'de'))
    } else if (sortBy.value === 'title-desc') {
      list.sort((a, b) => b.title.localeCompare(a.title, 'de'))
    } else if (sortBy.value === 'lecturer') {
      list.sort((a, b) => {
        const la = a.assigned_lecturers?.map((p) => p.name).join(', ') ?? ''
        const lb = b.assigned_lecturers?.map((p) => p.name).join(', ') ?? ''
        return la.localeCompare(lb, 'de') || a.title.localeCompare(b.title, 'de')
      })
    }
    return list
  })

  const selectedOrders = computed(() => {
    const idSet = new Set(selectedOrderIds.value)
    return sortedOrders.value.filter((order) => idSet.has(order.id))
  })

  watch(sortedOrders, (visible) => {
    const ids = new Set(visible.map((order) => order.id))
    const pruned = selectedOrderIds.value.filter((id) => ids.has(id))
    if (pruned.length !== selectedOrderIds.value.length) selectedOrderIds.value = pruned
  })

  function toggleOrderSelect(orderId: string, checked: boolean, shift = false) {
    const ids = sortedOrders.value.map((order) => order.id)
    const next = new Set(selectedOrderIds.value)
    if (
      shift &&
      lastSelectedOrderId.value &&
      ids.includes(lastSelectedOrderId.value) &&
      ids.includes(orderId)
    ) {
      const a = ids.indexOf(lastSelectedOrderId.value)
      const b = ids.indexOf(orderId)
      const [start, end] = a < b ? [a, b] : [b, a]
      for (const itemId of ids.slice(start, end + 1)) {
        if (checked) next.add(itemId)
        else next.delete(itemId)
      }
    } else if (checked) {
      next.add(orderId)
    } else {
      next.delete(orderId)
    }
    lastSelectedOrderId.value = orderId
    selectedOrderIds.value = [...next]
  }

  function selectAllOrders() {
    selectedOrderIds.value = sortedOrders.value.map((order) => order.id)
  }

  function clearOrderSelection() {
    selectedOrderIds.value = []
    lastSelectedOrderId.value = ''
  }

  const activeOrderFilters = computed<OrderFilterPill[]>(() => {
    const pills: OrderFilterPill[] = []
    if (query.value.trim()) {
      pills.push({ key: 'query', label: `Suche: ${query.value.trim()}`, clear: () => (query.value = '') })
    }
    if (orderView.value === 'all' && lecturerFilter.value !== 'all') {
      const person = boardLecturers.value.find((item) => item.id === lecturerFilter.value)
      pills.push({
        key: 'lecturer',
        label: `Lehrkraft: ${person?.display_name ?? 'Ausgewählt'}`,
        clear: () => (lecturerFilter.value = 'all'),
      })
    }
    if (orderView.value === 'mine' && month.value) {
      pills.push({
        key: 'month',
        label: `Monat: ${monthLabel.value}`,
        clear: () => upcoming(),
      })
    }
    if (sortBy.value !== 'default') {
      const labels: Record<string, string> = {
        'title-asc': 'Titel A–Z',
        'title-desc': 'Titel Z–A',
        lecturer: 'Lehrkraft A–Z',
      }
      pills.push({
        key: 'sort',
        label: `Sortierung: ${labels[sortBy.value] ?? sortBy.value}`,
        clear: () => (sortBy.value = 'default'),
      })
    }
    return pills
  })

  function resetOrderFilters() {
    query.value = ''
    lecturerFilter.value = 'all'
    sortBy.value = 'default'
    if (orderView.value === 'mine' && month.value) upcoming()
  }

  const orderViewItems: readonly ToggleGroupChoice[] = [
    { value: 'mine', label: 'Meine Aufträge' },
    { value: 'all', label: 'Alle bestätigten Aufträge' },
  ]

  function handleOrderViewChange(next: unknown) {
    if (next === 'mine' || next === 'all') setOrderView(next)
  }

  const lecturerFilterItems = computed(() => [
    { label: 'Alle Lehrkräfte', value: 'all' },
    ...boardLecturers.value.map((person) => ({ label: person.display_name, value: person.id })),
  ])

  const sortByItems = computed<Array<{ label: string; value: OrderSortBy }>>(() => [
    { label: 'Standardreihenfolge', value: 'default' },
    { label: 'Titel (A–Z)', value: 'title-asc' },
    { label: 'Titel (Z–A)', value: 'title-desc' },
    ...(orderView.value === 'all' ? [{ label: 'Lehrkraft (A–Z)', value: 'lecturer' as const }] : []),
  ])

  function onSortByChange(next: unknown) {
    if (next === 'default' || next === 'title-asc' || next === 'title-desc' || next === 'lecturer') {
      sortBy.value = next
    }
  }

  const moreActionItems = computed<DropdownMenuItem[][]>(() => [
    [
      ...(canManageJobs.value
        ? [
            {
              label: 'Auftragsänderungen',
              icon: 'i-lucide-arrow-left-right',
              onSelect: () => void router.push('/changes'),
            },
          ]
        : []),
      {
        label: 'Leistungsnachweise',
        icon: 'i-lucide-clipboard-check',
        onSelect: () => void router.push('/delivery?view=evidence'),
      },
    ],
    [
      {
        label: csvBusy.value ? 'CSV wird erstellt …' : 'CSV-Export',
        icon: 'i-lucide-download',
        disabled: !sortedOrders.value.length || csvBusy.value,
        onSelect: () => void exportOrdersCsv(false),
      },
    ],
  ])

  const canProposeSubstitution = computed(() =>
    Boolean(
      allocation.value && (allocation.value.lecturer_id === currentUserId.value || canManageJobs.value),
    ),
  )

  watch(selected, () => {
    sickDayNotice.value = ''
  })

  function released() {
    invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:', 'course-')
    sickDayNotice.value = 'Krankmeldung erfasst. Die freigegebenen Termine stehen als Vertretung bereit.'
    refresh.value++
    retry.value++
  }

  async function hydrateOrderDetails(orders: readonly { id: string }[], signal: AbortSignal) {
    const detailsById = new Map<string, JobDetail>()
    if (selectedJobDetail.value) detailsById.set(selectedJobDetail.value.id, selectedJobDetail.value)
    const actor = session.value
    if (!client || !actor) return { detailsById, truncated: 0 }
    const allMissing = orders.filter((order) => !detailsById.has(order.id))
    const truncated = Math.max(0, allMissing.length - MAX_EXPORT_HYDRATE)
    const missing = allMissing.slice(0, MAX_EXPORT_HYDRATE)
    for (let i = 0; i < missing.length; i += 10) {
      if (signal.aborted) return { detailsById, truncated }
      const chunk = missing.slice(i, i + 10)
      const results = await Promise.allSettled(chunk.map((order) => readJob(client, actor, order.id, signal)))
      for (const result of results) {
        if (result.status === 'fulfilled') detailsById.set(result.value.id, result.value)
      }
    }
    return { detailsById, truncated }
  }

  async function exportOrdersIcs(onlySelected = false) {
    const source = onlySelected ? selectedOrders.value : sortedOrders.value
    if (!source.length || icsBusy.value) return
    csvNotice.value = ''
    icsController?.abort()
    const controller = new AbortController()
    icsController = controller
    icsBusy.value = true
    try {
      const { detailsById, truncated } = await hydrateOrderDetails(source, controller.signal)
      if (controller.signal.aborted) return
      const events = source.flatMap((order) => {
        const detail = detailsById.get(order.id)
        if (!detail) return []
        return detail.job_sessions
          .filter((slot) => Date.parse(slot.ends_at) > Date.parse(slot.starts_at))
          .map((slot) => ({
            id: slot.id,
            kind: 'assignment' as const,
            title: detail.title || order.title || 'Bestätigter Auftrag',
            starts_at: slot.starts_at,
            ends_at: slot.ends_at,
            time_zone: detail.time_zone || localZone || 'UTC',
          }))
      })
      if (truncated > 0) {
        csvNotice.value = `Hinweis: Für ${MAX_EXPORT_HYDRATE} Aufträge wurden Termine geladen (${truncated} weitere nicht enthalten).`
      }
      if (!events.length) {
        csvNotice.value = 'Keine Termine für den ICS-Export verfügbar.'
        return
      }
      saveBlob(
        new Blob([calendarFile(events, 'Bestätigte Aufträge')], { type: 'text/calendar;charset=utf-8' }),
        onlySelected ? 'luminovia-auftraege-auswahl.ics' : 'luminovia-auftraege.ics',
      )
    } finally {
      if (icsController === controller) {
        icsController = undefined
        icsBusy.value = false
      }
    }
  }

  async function exportOrdersCsv(onlySelected = false) {
    const source = onlySelected ? selectedOrders.value : sortedOrders.value
    if (!source.length || csvBusy.value) return
    csvNotice.value = ''
    const ordersToExport = [...source]
    let detailsById = new Map<string, JobDetail>()
    let truncated = 0
    csvController?.abort()
    const controller = new AbortController()
    csvController = controller
    csvBusy.value = true
    try {
      const hydrated = await hydrateOrderDetails(ordersToExport, controller.signal)
      if (controller.signal.aborted) return
      detailsById = hydrated.detailsById
      truncated = hydrated.truncated
    } finally {
      if (csvController === controller) {
        csvController = undefined
        csvBusy.value = false
      }
    }
    if (truncated > 0) {
      csvNotice.value = `Hinweis: Für ${MAX_EXPORT_HYDRATE} Aufträge wurden Details geladen (${truncated} weitere ohne Termin-/Betragsdetails exportiert).`
    }
    const header =
      orderView.value === 'all'
        ? [
            'Titel',
            'Unternehmen',
            'Termine',
            'Stunden',
            'Betrag',
            'Währung',
            'Zugewiesene Lehrkräfte',
            'Auftrags-ID',
          ]
        : ['Titel', 'Unternehmen', 'Termine', 'Stunden', 'Betrag', 'Währung', 'Auftrags-ID']
    downloadCsv(
      orderView.value === 'all' ? 'luminovia-bestaetigte-auftraege.csv' : 'luminovia-meine-auftraege.csv',
      header,
      ordersToExport.map((order) => {
        const detail = detailsById.get(order.id)
        const dates = detail?.job_sessions.length
          ? detail.job_sessions
              .map((slot) => jobTime(detail.time_zone, slot.starts_at, slot.ends_at))
              .join('; ')
          : ''
        const hours = detail ? summarizeJobHours(detail) : ''
        const amount =
          detail?.total_amount ??
          (allocation.value?.job_id === order.id ? (allocation.value.total_amount ?? '') : '')
        const currency =
          detail?.currency ?? (allocation.value?.job_id === order.id ? (allocation.value.currency ?? '') : '')
        const customer = detail ? jobCustomer(detail) : ''
        return orderView.value === 'all'
          ? [
              order.title,
              customer,
              dates,
              hours,
              amount,
              currency,
              order.assigned_lecturers?.map((person) => person.name).join(', ') ?? '',
              order.id,
            ]
          : [order.title, customer, dates, hours, amount, currency, order.id]
      }),
    )
  }

  function openAcceptDialog(item: JobSubstitution) {
    acceptTarget.value = item
    acceptTerms.value = false
    substitutionError.value = ''
    substitutionNotice.value = ''
  }

  async function respondSubstitution(
    item: JobSubstitution,
    action: 'accept' | 'decline' | 'withdraw',
    acceptedTerms = false,
  ) {
    const actor = session.value
    if (!client || !actor || substitutionActingId.value) return
    if (action === 'accept' && (!acceptedTerms || !item.quote_hash)) return
    substitutionActionController?.abort()
    const controller = new AbortController()
    substitutionActionController = controller
    substitutionActingId.value = item.id
    substitutionNotice.value = ''
    substitutionError.value = ''
    const requestSignature = JSON.stringify([item.id, action, acceptedTerms])
    let requestId = substitutionRequestKeys.get(requestSignature)
    if (!requestId) {
      requestId = crypto.randomUUID()
      substitutionRequestKeys.set(requestSignature, requestId)
    }
    try {
      const raw = await sessionRequest(
        client,
        actor,
        'respond_job_substitution',
        {
          p_offer_id: item.id,
          p_action: action,
          p_quote_hash: action === 'accept' ? item.quote_hash : null,
          p_request_id: requestId,
          p_accept_terms: action === 'accept' ? acceptedTerms : false,
        },
        controller.signal,
      )
      if (controller.signal.aborted) return
      substitutionRequestKeys.delete(requestSignature)
      const result = respondResultSchema.parse(raw)
      acceptTarget.value = undefined
      const label = respondStatusLabels[result.status] ?? `Status: ${result.status}`
      if (result.status === 'confirmed' || result.status === 'declined' || result.status === 'withdrawn') {
        substitutionNotice.value = label
      } else {
        substitutionError.value = label
      }
      if (result.status === 'confirmed') {
        invalidateDomainQueries('orders:', 'agenda', 'dashboard', 'cq:', 'course-')
        refresh.value++
        retry.value++
      }
      await loadSubstitutions()
    } catch (error) {
      if (!controller.signal.aborted) {
        substitutionError.value =
          jobError(error) === 'denied'
            ? 'Keine Berechtigung für diese Vertretungsaktion.'
            : 'Vertretungsaktion konnte nicht gespeichert werden.'
      }
    } finally {
      if (substitutionActionController === controller) {
        substitutionActionController = undefined
        substitutionActingId.value = ''
      }
    }
  }

  function openProposeDialog() {
    if (!canProposeSubstitution.value) return
    proposeOpen.value = true
    proposeSearch.value = ''
    proposeCandidates.value = []
    proposeCandidatesSearched.value = false
    proposeSelectedUserId.value = ''
    proposeReason.value = ''
    proposeError.value = ''
    proposeRequestKey = crypto.randomUUID()
    void searchCandidates()
  }

  async function searchCandidates() {
    const actor = session.value
    const current = allocation.value
    if (!client || !actor || !current) return
    candidateController?.abort()
    const controller = new AbortController()
    candidateController = controller
    proposeCandidatesLoading.value = true
    proposeError.value = ''
    try {
      const raw = await sessionRequest(
        client,
        actor,
        'substitution_candidates',
        { p_claim_id: current.id, p_search: proposeSearch.value.trim(), p_limit: 30 },
        controller.signal,
      )
      if (controller.signal.aborted) return
      proposeCandidates.value = candidateListSchema.parse(raw)
      proposeCandidatesSearched.value = true
    } catch (error) {
      if (!controller.signal.aborted) {
        proposeError.value =
          jobError(error) === 'denied'
            ? 'Keine Berechtigung zum Laden möglicher Vertretungen.'
            : 'Vertretungskandidaten konnten nicht geladen werden.'
      }
    } finally {
      if (candidateController === controller) {
        candidateController = undefined
        proposeCandidatesLoading.value = false
      }
    }
  }

  async function submitProposal() {
    const actor = session.value
    const current = allocation.value
    const reason = proposeReason.value.trim()
    if (!client || !actor || !current || proposeBusy.value) return
    if (!proposeSelectedUserId.value) {
      proposeError.value = 'Bitte eine Lehrkraft auswählen.'
      return
    }
    if (reason.length < 5 || reason.length > 1000) {
      proposeError.value = 'Bitte eine Begründung mit 5 bis 1.000 Zeichen eingeben.'
      return
    }
    substitutionActionController?.abort()
    const controller = new AbortController()
    substitutionActionController = controller
    proposeBusy.value = true
    proposeError.value = ''
    substitutionNotice.value = ''
    substitutionError.value = ''
    try {
      const raw = await sessionRequest(
        client,
        actor,
        'propose_job_substitution',
        {
          p_claim_id: current.id,
          p_target_user_id: proposeSelectedUserId.value,
          p_request_id: proposeRequestKey || crypto.randomUUID(),
          p_reason: reason,
        },
        controller.signal,
      )
      if (controller.signal.aborted) return
      z.uuid().parse(raw)
      proposeOpen.value = false
      substitutionsOpen.value = true
      substitutionNotice.value = 'Direkte Vertretungsanfrage gesendet.'
      await loadSubstitutions()
    } catch (error) {
      if (!controller.signal.aborted) {
        proposeError.value =
          jobError(error) === 'denied'
            ? 'Keine Berechtigung für diesen Vertretungsvorschlag.'
            : 'Vertretungsanfrage konnte nicht gesendet werden. Bitte Voraussetzungen und Frist prüfen.'
      }
    } finally {
      if (substitutionActionController === controller) {
        substitutionActionController = undefined
        proposeBusy.value = false
      }
    }
  }

  return {
    capabilities,
    permissions,
    localZone,
    sickDayNotice,
    pricesNotice,
    substitutionsOpen,
    substitutions,
    substitutionsState,
    substitutionsLoaded,
    pendingSubstitutionsCount,
    substitutionActingId,
    substitutionNotice,
    substitutionError,
    csvBusy,
    csvNotice,
    icsBusy,
    acceptTarget,
    acceptTerms,
    proposeOpen,
    proposeSearch,
    proposeCandidates,
    proposeCandidatesLoading,
    proposeCandidatesSearched,
    proposeSelectedUserId,
    proposeReason,
    proposeBusy,
    proposeError,
    loadSubstitutions,
    directEditTarget,
    deleteTarget,
    hasJobDeleteAccess,
    deletionCtx,
    openDirectEdit,
    openDeleteOrder,
    onDirectEditSaved,
    onOrderDeleted,
    orderView,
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
    sortBy,
    selectMode,
    selectedOrderIds,
    sortedOrders,
    toggleOrderSelect,
    selectAllOrders,
    clearOrderSelection,
    activeOrderFilters,
    resetOrderFilters,
    orderViewItems,
    handleOrderViewChange,
    lecturerFilterItems,
    sortByItems,
    onSortByChange,
    moreActionItems,
    canProposeSubstitution,
    released,
    exportOrdersIcs,
    exportOrdersCsv,
    openAcceptDialog,
    respondSubstitution,
    openProposeDialog,
    searchCandidates,
    submitProposal,
  }
}
