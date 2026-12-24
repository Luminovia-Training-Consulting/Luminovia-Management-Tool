<script setup lang="ts">
import {
  ArrowLeftRight,
  ChevronDown,
  ChevronRight,
  ClipboardCheck,
  Download,
  Pencil,
  RefreshCw,
  Trash2,
  UserPlus,
  X,
} from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRoute } from '#app'
import { RouterLink, useRouter } from 'vue-router'
import { z } from 'zod'
const InternalCoursePricesCard = defineAsyncComponent(
  () => import('~/components/templates/InternalCoursePricesCard.vue'),
)
const JobSubstitutionsCard = defineAsyncComponent(
  () => import('~/components/organisms/JobSubstitutionsCard.vue'),
)
const AssignmentCompensation = defineAsyncComponent(
  () => import('~/components/templates/AssignmentCompensation.vue'),
)
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const JobLinks = defineAsyncComponent(() => import('~/components/templates/JobLinks.vue'))
const JobSickDay = defineAsyncComponent(() => import('~/components/templates/JobSickDay.vue'))
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import OrderHistorySection from '~/components/molecules/OrderHistorySection.vue'
import OrderListHeader from '~/components/molecules/OrderListHeader.vue'
import OrderActivity from '~/components/organisms/OrderActivity.vue'
import OrderDetails from '~/components/organisms/OrderDetails.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import { useInstallation } from '~/composables/useInstallation'
import { useOrdersWorkspace } from '~/composables/useOrdersWorkspace'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { calendarFile } from '../../../shared/calendar/ical'
import {
  jobCustomer,
  jobError,
  jobMode,
  jobTime,
  jobTotal,
  readJob,
  type JobDetail,
  type JobError,
} from '~/lib/jobs'
import {
  formatSubstitutionAmount,
  formatSubstitutionTime,
  loadJobSubstitutions,
  type JobSubstitution,
} from '~/lib/job-substitutions'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries } from '~/lib/query-client'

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
const proposeCandidates = shallowRef<Array<{ id: string; display_name: string }>>([])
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

const sortBy = ref<'default' | 'title-asc' | 'title-desc' | 'lecturer'>('default')
const selectMode = ref(false)
const selectedOrderIds = shallowRef<string[]>([])
const nextShiftKey = ref(false)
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

function toggleOrderSelect(orderId: string, checked: boolean) {
  const shift = nextShiftKey.value
  nextShiftKey.value = false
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

const activeOrderFilters = computed(() => {
  const pills: Array<{ key: string; label: string; clear: () => void }> = []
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

const moreActionItems = computed<MenuActionItem[]>(() => [
  ...(canManageJobs.value ? [{ key: 'changes', label: 'Auftragsänderungen', icon: ArrowLeftRight }] : []),
  { key: 'evidence', label: 'Leistungsnachweise', icon: ClipboardCheck },
  {
    key: 'export',
    label: csvBusy.value ? 'CSV wird erstellt …' : 'CSV-Export',
    icon: Download,
    disabled: !sortedOrders.value.length || csvBusy.value,
    separatorBefore: true,
  },
])

function handleMoreAction(key: string) {
  if (key === 'changes') void router.push('/changes')
  else if (key === 'evidence') void router.push('/delivery?view=evidence')
  else if (key === 'export') void exportOrdersCsv(false)
}

const canProposeSubstitution = computed(() =>
  Boolean(allocation.value && (allocation.value.lecturer_id === currentUserId.value || canManageJobs.value)),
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

const MAX_EXPORT_HYDRATE = 200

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
</script>

<template>
  <div class="flex items-start gap-5">
    <div class="grid min-w-0 flex-1 gap-4">
      <div class="flex flex-wrap items-center gap-2">
        <Button v-if="canManageJobs" variant="accent" shape="pill" as-child>
          <RouterLink to="/job-board">Auftragsverwaltung</RouterLink>
        </Button>
        <Button v-else variant="accent" shape="pill" as-child>
          <RouterLink to="/changes"><ArrowLeftRight aria-hidden="true" />Auftragsänderungen</RouterLink>
        </Button>
        <DropdownMenu :items="moreActionItems" label="Aktionen" @select="handleMoreAction">
          <template #trigger>
            <Button variant="outline" shape="pill">
              Weitere Aktionen
              <ChevronDown aria-hidden="true" />
            </Button>
          </template>
        </DropdownMenu>
      </div>
      <ToggleGroup
        v-if="canManageJobs"
        :model-value="orderView"
        :items="orderViewItems"
        label="Auftragsansicht"
        class="w-full max-w-md"
        @update:model-value="handleOrderViewChange"
      />
      <Alert v-if="pricesNotice" tone="success">{{ pricesNotice }}</Alert>
      <InternalCoursePricesCard
        v-if="currentUserId && permissions.includes('finance.manage')"
        @saved="(count) => (pricesNotice = `${count} Kundenpreise wurden gespeichert.`)"
      />
      <Disclosure v-model:open="substitutionsOpen" class="rounded-2xl">
        <template #summary>
          <span class="flex items-center gap-2">
            <span>Vertretungen</span>
            <Badge v-if="pendingSubstitutionsCount > 0" variant="warning" class="tabular-nums">
              {{ pendingSubstitutionsCount }} offen
            </Badge>
          </span>
        </template>
        <JobSubstitutionsCard
          v-if="substitutionsOpen"
          :items="substitutions"
          :state="substitutionsState"
          :loaded="substitutionsLoaded"
          :busy="substitutionsState === 'loading' || !!substitutionActingId"
          :acting-id="substitutionActingId"
          :notice="substitutionNotice"
          :error="substitutionError"
          :can-propose="canProposeSubstitution"
          @refresh="loadSubstitutions"
          @retry="loadSubstitutions"
          @propose="openProposeDialog"
          @accept="openAcceptDialog"
          @decline="(item) => respondSubstitution(item, 'decline')"
          @withdraw="(item) => respondSubstitution(item, 'withdraw')"
        />
      </Disclosure>
      <Card accent="peach" class="min-w-0 overflow-hidden rounded-2xl p-0">
        <OrderListHeader
          v-if="orderView === 'mine'"
          v-model:query="query"
          :receipt="receipt"
          :month="month"
          :month-label="monthLabel"
          :show-limit-notice="!month && rows.length === 100"
          @refresh="refresh++"
          @upcoming="upcoming"
          @move="move"
        />
        <header v-else class="space-y-4 border-b border-hairline/80 surface-hero tone-peach p-5">
          <Alert v-if="receipt" tone="info">{{ receipt }}</Alert>
          <div class="flex items-center justify-between gap-3">
            <h2 class="font-display text-xl font-semibold tracking-tight">Alle bestätigten Aufträge</h2>
            <Button
              variant="tinted"
              size="icon"
              shape="pill"
              aria-label="Bestätigte Aufträge aktualisieren"
              @click="refresh++"
              ><RefreshCw aria-hidden="true"
            /></Button>
          </div>
          <div class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto]">
            <SearchField
              v-model="query"
              label="Bestätigte Aufträge durchsuchen"
              placeholder="Titel oder Lehrkraft suchen"
            />
            <Select v-if="boardLecturers.length" v-model="lecturerFilter" aria-label="Lehrkraft filtern">
              <option value="all">Alle Lehrkräfte</option>
              <option v-for="person in boardLecturers" :key="person.id" :value="person.id">
                {{ person.display_name }}
              </option>
            </Select>
          </div>
        </header>
        <div class="grid gap-2 border-b border-hairline/80 bg-surface-muted/25 px-5 py-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2">
              <Select v-model="sortBy" aria-label="Aufträge sortieren" class="w-auto min-w-44">
                <option value="default">Standardreihenfolge</option>
                <option value="title-asc">Titel (A–Z)</option>
                <option value="title-desc">Titel (Z–A)</option>
                <option v-if="orderView === 'all'" value="lecturer">Lehrkraft (A–Z)</option>
              </Select>
              <Button
                v-if="sortedOrders.length"
                size="sm"
                :variant="selectMode ? 'tinted' : 'outline'"
                shape="pill"
                :aria-pressed="selectMode"
                @click="selectMode = !selectMode"
              >
                {{ selectMode ? 'Auswahl beenden' : 'Auswählen' }}
              </Button>
              <Badge v-if="refreshing" variant="neutral">Aktualisiert …</Badge>
            </div>
            <div
              v-if="sortedOrders.length && selectMode"
              class="flex flex-wrap items-center gap-2 text-xs"
              role="region"
              aria-label="Mehrfachauswahl für Aufträge"
            >
              <span class="font-medium text-muted-foreground tabular-nums">
                {{ selectedOrderIds.length }} ausgewählt
              </span>
              <Button size="sm" variant="outline" shape="pill" @click="selectAllOrders">
                Alle auswählen
              </Button>
              <Button
                v-if="selectedOrderIds.length"
                size="sm"
                variant="ghost"
                shape="pill"
                @click="clearOrderSelection"
              >
                Auswahl aufheben
              </Button>
              <Button
                v-if="selectedOrderIds.length"
                size="sm"
                variant="outline"
                shape="pill"
                :disabled="csvBusy"
                @click="exportOrdersCsv(true)"
              >
                <Download class="size-3.5" aria-hidden="true" />
                Auswahl CSV ({{ selectedOrderIds.length }})
              </Button>
              <Button
                v-if="selectedOrderIds.length"
                size="sm"
                variant="outline"
                shape="pill"
                :disabled="icsBusy"
                @click="exportOrdersIcs(true)"
              >
                <Download class="size-3.5" aria-hidden="true" />
                {{ icsBusy ? 'ICS lädt …' : `Auswahl ICS (${selectedOrderIds.length})` }}
              </Button>
            </div>
          </div>
          <div v-if="activeOrderFilters.length" class="flex flex-wrap items-center gap-1.5">
            <Button
              v-for="pill in activeOrderFilters"
              :key="pill.key"
              size="sm"
              variant="secondary"
              shape="pill"
              class="h-7 gap-1 px-2.5 text-xs"
              @click="pill.clear()"
            >
              {{ pill.label }}
              <X class="size-3" aria-hidden="true" />
            </Button>
            <Button
              v-if="activeOrderFilters.length > 1"
              size="sm"
              variant="ghost"
              shape="pill"
              class="h-7 px-2.5 text-xs"
              @click="resetOrderFilters"
            >
              Filter zurücksetzen
            </Button>
          </div>
          <Alert v-if="csvNotice" tone="info">{{ csvNotice }}</Alert>
          <Alert v-if="listError" tone="destructive">{{ listError }}</Alert>
        </div>
        <AsyncState v-if="status" :state="status" @retry="refresh++" />
        <AsyncState
          v-else-if="!sortedOrders.length"
          state="empty"
          message="Keine bestätigten Aufträge für diese Auswahl."
        />
        <ul v-else class="divide-y divide-hairline/80" @pointerdown.capture="nextShiftKey = $event.shiftKey">
          <li v-for="order in sortedOrders" :key="order.id" class="list-row-virtual flex items-center ps-3">
            <Checkbox
              v-if="selectMode"
              class="shrink-0"
              :model-value="selectedOrderIds.includes(order.id)"
              :aria-label="order.title + ' auswählen'"
              @update:model-value="toggleOrderSelect(order.id, Boolean($event))"
            />
            <Button
              variant="ghost"
              :class="[
                'h-auto min-w-0 flex-1 justify-between rounded-none px-4 py-4 text-left whitespace-normal',
                selected?.id === order.id &&
                  'bg-primary/10 text-primary hover:bg-primary/15 hover:text-primary',
              ]"
              :aria-pressed="selected?.id === order.id"
              @click="choose(order.id)"
            >
              <span class="grid min-w-0 gap-0.5">
                <span class="min-w-0 font-medium wrap-anywhere">{{ order.title }}</span>
                <span
                  v-if="orderView === 'all' && order.assigned_lecturers?.length"
                  class="text-xs font-normal text-muted-foreground wrap-anywhere"
                >
                  {{ order.assigned_lecturers.map((person) => person.name).join(', ') }}
                </span>
              </span>
              <ChevronRight aria-hidden="true" class="shrink-0" />
            </Button>
            <div v-if="canManageJobs" class="flex shrink-0 items-center gap-1 pe-2">
              <Button
                variant="ghost"
                size="icon"
                shape="pill"
                class="size-8"
                :aria-label="`${order.title} bearbeiten`"
                @click.stop="openDirectEdit(order.id, order.title)"
              >
                <Pencil class="size-3.5" aria-hidden="true" />
              </Button>
              <Button
                v-if="hasJobDeleteAccess"
                variant="ghost"
                size="icon"
                shape="pill"
                class="size-8 text-danger hover:bg-danger/10 hover:text-danger"
                :aria-label="`${order.title} löschen`"
                @click.stop="openDeleteOrder(order.id, order.title)"
              >
                <Trash2 class="size-3.5" aria-hidden="true" />
              </Button>
            </div>
          </li>
        </ul>
        <div
          v-if="orderView === 'all' && (allHasMore || loadMoreError) && !status"
          class="grid justify-items-center gap-2 border-t border-hairline/80 p-4"
        >
          <Alert v-if="loadMoreError" tone="destructive" class="w-full">{{ loadMoreError }}</Alert>
          <Button
            v-if="allHasMore"
            variant="outline"
            shape="pill"
            size="sm"
            :disabled="loadingMore"
            @click="loadMoreOrders"
          >
            {{
              loadingMore
                ? 'Wird geladen …'
                : loadMoreError
                  ? 'Erneut versuchen'
                  : 'Weitere bestätigte Aufträge laden'
            }}
          </Button>
        </div>
        <OrderHistorySection
          v-if="orderView === 'mine' && !status"
          :open="historyOpen"
          :can-manage-jobs="canManageJobs"
          :status="historyStatus"
          :rows="historyRows"
          :page="historyPage"
          :more="historyMore"
          @toggle="historyOpen = !historyOpen"
          @retry="historyRetry++"
          @page-change="historyPage += $event"
        />
      </Card>
    </div>

    <Dialog
      :open="!!selected"
      :title="selected?.title ?? 'Auftrag'"
      class="max-h-[92dvh] w-[min(60rem,calc(100%-2rem))]"
      @update:open="
        (open) => {
          if (!open) choose()
        }
      "
    >
      <div class="grid gap-4">
        <AsyncState v-if="detailError" :state="detailError" @retry="retry++" />
        <template v-else-if="allocation">
          <OrderDetails
            :allocation="allocation"
            :title="selected?.title"
            :files="files"
            :file-error="fileError"
            :pending="pending"
            :failed="failed"
            @retry="retry++"
            @download="download"
          />
          <Alert v-if="sickDayNotice" tone="success">{{ sickDayNotice }}</Alert>
          <JobLinks :job="allocation.job_id" :lms="capabilities?.lms === true" />
          <Button
            v-if="canManageJobs"
            variant="outline"
            shape="pill"
            size="sm"
            class="justify-self-start"
            @click="openDirectEdit(allocation.job_id, selected?.title)"
          >
            <Pencil aria-hidden="true" />
            Auftrag bearbeiten
          </Button>
          <Button
            v-if="canProposeSubstitution"
            variant="outline"
            shape="pill"
            size="sm"
            class="justify-self-start"
            @click="openProposeDialog"
          >
            <UserPlus aria-hidden="true" />
            Vertretung vorschlagen
          </Button>
          <template v-if="allocation.lecturer_id === currentUserId">
            <Button variant="accent" shape="pill" size="sm" class="justify-self-start" as-child>
              <RouterLink :to="{ path: '/changes', query: { claim: allocation.id } }">
                <ArrowLeftRight aria-hidden="true" />Änderungen anfragen
              </RouterLink>
            </Button>
            <JobSickDay :assignment="allocation" :zone="localZone" @released="released" />
          </template>
          <AssignmentCompensation
            v-if="allocation.lecturer_id === currentUserId"
            :key="allocation.id"
            :claim="allocation.id"
          />
          <OrderActivity
            v-if="activity"
            :context="activity.context"
            :withdrawal="activity.withdrawal"
            :busy="!!pending"
            :failure="withdrawalError"
            @withdraw="withdraw"
            @retry="retry++"
          />
          <AsyncState v-else state="loading" />
        </template>
        <template v-else-if="selectedJobDetail">
          <div class="grid gap-2">
            <Badge variant="success" class="justify-self-start">Besetzt · Bestätigter Auftrag</Badge>
            <p v-if="selected?.assigned_lecturers?.length" class="text-sm text-muted-foreground">
              Zugewiesen an:
              <span class="font-medium text-foreground">
                {{ selected.assigned_lecturers.map((person) => person.name).join(', ') }}
              </span>
            </p>
            <p v-if="jobCustomer(selectedJobDetail)" class="text-sm text-muted-foreground">
              Unternehmen: {{ jobCustomer(selectedJobDetail) }}
            </p>
            <p class="text-sm text-muted-foreground">
              Durchführung: {{ jobMode(selectedJobDetail) }}
              <template v-if="selectedJobDetail.location"> · {{ selectedJobDetail.location }}</template>
            </p>
            <p v-if="jobTotal(selectedJobDetail)" class="text-lg font-semibold tabular-nums">
              {{ jobTotal(selectedJobDetail) }}
            </p>
          </div>
          <section v-if="selectedJobDetail.job_sessions.length" class="space-y-2">
            <h3 class="font-semibold">Auftragstermine</h3>
            <p class="text-xs text-muted-foreground">Zeitzone · {{ selectedJobDetail.time_zone }}</p>
            <ol class="border-s ps-4">
              <li
                v-for="slot in selectedJobDetail.job_sessions"
                :key="slot.id"
                class="list-disc py-1.5 text-sm marker:text-primary"
              >
                {{ jobTime(selectedJobDetail.time_zone, slot.starts_at, slot.ends_at) }}
              </li>
            </ol>
          </section>
          <JobLinks :job="selectedJobDetail.id" :lms="capabilities?.lms === true" />
          <div class="flex flex-wrap gap-2">
            <Button
              v-if="canManageJobs"
              variant="outline"
              shape="pill"
              size="sm"
              @click="openDirectEdit(selectedJobDetail.id, selectedJobDetail.title)"
            >
              <Pencil aria-hidden="true" />
              Auftrag bearbeiten
            </Button>
            <Button variant="accent" shape="pill" size="sm" as-child>
              <RouterLink :to="{ path: '/job-board', query: { job: selectedJobDetail.id } }">
                Im Auftragsboard verwalten
              </RouterLink>
            </Button>
            <Button v-if="selectedCourseRunId" variant="outline" shape="pill" size="sm" as-child>
              <RouterLink :to="{ path: '/courses', query: { run: selectedCourseRunId, view: 'course' } }">
                Zum Kurs
              </RouterLink>
            </Button>
          </div>
        </template>
        <AsyncState v-else state="loading" />
      </div>
    </Dialog>

    <JobDirectEditDialog
      v-if="canManageJobs && directEditTarget"
      :open="true"
      :job-id="directEditTarget.id"
      :job-title="directEditTarget.title"
      @update:open="
        (open) => {
          if (!open) directEditTarget = undefined
        }
      "
      @saved="onDirectEditSaved"
    />
    <PermanentDeletionDialog
      v-if="canManageJobs && hasJobDeleteAccess && deleteTarget && deletionCtx"
      :open="true"
      :ctx="deletionCtx"
      kind="job"
      :target-id="deleteTarget.id"
      :target-label="deleteTarget.title || 'Auftrag'"
      @update:open="
        (open) => {
          if (!open) deleteTarget = undefined
        }
      "
      @deleted="onOrderDeleted"
    />

    <Dialog
      :open="!!acceptTarget"
      title="Vertretung verbindlich annehmen"
      :description="acceptTarget?.quote.title || 'Vertretungsanfrage'"
      @update:open="!$event && !substitutionActingId && (acceptTarget = undefined)"
    >
      <div v-if="acceptTarget" class="grid gap-3 text-sm">
        <p v-if="acceptTarget.quote.customer_name" class="text-muted-foreground">
          {{ acceptTarget.quote.customer_name }}
        </p>
        <p
          v-if="formatSubstitutionAmount(acceptTarget.quote.total_amount, acceptTarget.quote.currency, null)"
          class="font-medium tabular-nums"
        >
          Gesamtbetrag:
          {{ formatSubstitutionAmount(acceptTarget.quote.total_amount, acceptTarget.quote.currency, null) }}
        </p>
        <ul v-if="acceptTarget.quote.sessions.length" class="grid gap-1 text-xs text-muted-foreground">
          <li v-for="(slot, idx) in acceptTarget.quote.sessions.slice(0, 5)" :key="idx" class="tabular-nums">
            {{ formatSubstitutionTime(acceptTarget.quote.time_zone, slot.starts_at, slot.ends_at) }}
          </li>
        </ul>
        <Checkbox v-model="acceptTerms" :disabled="!!substitutionActingId">
          Ich akzeptiere die Konditionen und Termine dieser Vertretung verbindlich.
        </Checkbox>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="!!substitutionActingId" @click="acceptTarget = undefined">
            Abbrechen
          </Button>
          <Button
            :disabled="!acceptTerms || !!substitutionActingId"
            @click="acceptTarget && respondSubstitution(acceptTarget, 'accept', acceptTerms)"
          >
            Verbindlich annehmen
          </Button>
        </div>
      </template>
    </Dialog>

    <Dialog
      :open="proposeOpen"
      class="max-h-[90dvh] w-[min(42rem,calc(100%-2rem))]"
      title="Direkte Vertretung vorschlagen"
      :description="selected?.title"
      @update:open="!$event && !proposeBusy && (proposeOpen = false)"
    >
      <form class="grid gap-4 text-sm" @submit.prevent="submitProposal">
        <div class="flex flex-wrap items-end gap-2">
          <label class="grid min-w-44 flex-1 gap-1 text-xs font-medium text-muted-foreground">
            Kollegin oder Kollege suchen
            <SearchField
              v-model="proposeSearch"
              label="Kollegin oder Kollege suchen"
              maxlength="120"
              placeholder="Name eingeben …"
              :disabled="proposeBusy"
              @keydown.enter.prevent="searchCandidates"
            />
          </label>
          <Button
            type="button"
            variant="outline"
            :disabled="proposeCandidatesLoading || proposeBusy"
            @click="searchCandidates"
          >
            Suchen
          </Button>
        </div>
        <AsyncState v-if="proposeCandidatesLoading" state="loading" />
        <p
          v-else-if="proposeCandidatesSearched && !proposeCandidates.length"
          class="text-xs text-muted-foreground"
        >
          Keine verfügbaren Lehrkräfte für diesen Einsatz gefunden.
        </p>
        <ul v-else-if="proposeCandidates.length" class="grid max-h-48 gap-1.5 overflow-y-auto">
          <li v-for="candidate in proposeCandidates" :key="candidate.id">
            <Button
              type="button"
              :variant="proposeSelectedUserId === candidate.id ? 'brand' : 'outline'"
              class="w-full justify-start"
              :disabled="proposeBusy"
              @click="proposeSelectedUserId = candidate.id"
            >
              {{ candidate.display_name }}
            </Button>
          </li>
        </ul>
        <label class="grid gap-1 text-xs font-medium text-muted-foreground">
          Begründung (mindestens 5 Zeichen)
          <Textarea v-model="proposeReason" rows="3" maxlength="1000" required :disabled="proposeBusy" />
        </label>
        <Alert v-if="proposeError" tone="destructive">{{ proposeError }}</Alert>
        <div class="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" :disabled="proposeBusy" @click="proposeOpen = false">
            Abbrechen
          </Button>
          <Button
            type="submit"
            :disabled="proposeBusy || !proposeSelectedUserId || proposeReason.trim().length < 5"
          >
            {{ proposeBusy ? 'Wird gesendet …' : 'Anfrage senden' }}
          </Button>
        </div>
      </form>
    </Dialog>
  </div>
</template>
