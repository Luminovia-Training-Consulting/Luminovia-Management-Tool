<script setup lang="ts">
import { useRoute } from '#app'
import { Copy, Download, SlidersHorizontal, X } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobBoardColumn from '~/components/organisms/JobBoardColumn.vue'
import JobBoardHeader from '~/components/organisms/JobBoardHeader.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Popover from '~/components/ui/Popover.vue'
import Select from '~/components/ui/Select.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { coursePageSize, courseRequest } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import {
  buildDeletionAttempt,
  confirmEntityDeletion,
  deletionAccess,
  previewEntityDeletion,
  type DeletionPlan,
} from '~/lib/entity-removal'
import { deCollator } from '~/lib/format-cache'
import {
  boardPageLimit,
  columns,
  decideWithdrawal,
  moveRequest,
  pendingWithdrawals,
  readBoard,
  readBoardPage,
  transition,
  type BoardContext,
  type BoardLecturer,
  type Move,
  type Offer,
  type WithdrawalCase,
} from '~/lib/job-board'
import { jobError, jobStatus, type JobError } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries } from '~/lib/query-client'

const JobMoveInspector = defineAsyncComponent(() => import('~/components/organisms/JobMoveInspector.vue'))
const JobWithdrawals = defineAsyncComponent(() => import('~/components/organisms/JobWithdrawals.vue'))
const JobAppeals = defineAsyncComponent(() => import('~/components/templates/JobAppeals.vue'))
const JobBoardTarget = defineAsyncComponent(() => import('~/components/templates/JobBoardTarget.vue'))
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const jobLifecycleDuplicateSchema = z.object({
  version: z.int().nonnegative(),
  can_duplicate: z.boolean().optional(),
})

const runLecturersSchema = z.array(
  z.object({
    id: z.string(),
    created_at: z.string(),
    jobs: z.array(
      z.object({
        id: z.string(),
        job_claims: z
          .array(
            z.object({
              status: z.string().optional(),
              profiles: z.object({ display_name: z.string() }).nullable().optional(),
            }),
          )
          .optional(),
      }),
    ),
  }),
)

type CapacityFilter = 'all' | 'open' | 'full' | 'empty'
type BoardSort = 'newest' | 'oldest' | 'title-asc' | 'title-desc' | 'capacity' | 'confirmed'

const route = useRoute()
const targeted = computed(() => 'job' in route.query || 'withdrawal' in route.query)
const appeals = computed(() => route.query.view === 'appeals')
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const actorId = computed(() => (authenticated.value ? (session.value?.user.id ?? '') : ''))
const { capabilities } = useInstallation()
const hasJobDeleteAccess = ref(false)
const canBulkDeleteJobs = computed(
  () =>
    permissions.value.includes('jobs.manage') &&
    capabilities.value?.edition === 'internal' &&
    hasJobDeleteAccess.value,
)
const rows = shallowRef<Offer[]>([])
const lecturersByJob = shallowRef<ReadonlyMap<string, string[]>>(new Map())
const boardLecturers = shallowRef<BoardLecturer[]>([])
const query = ref('')
const debouncedQuery = ref('')
const selectedLecturer = ref('all')
const statusFilter = ref<'all' | Offer['status']>('all')
const capacityFilter = ref<CapacityFilter>('all')
const sortBy = ref<BoardSort>('newest')
const refreshing = ref(false)
const hasMore = ref(false)
const nextCursor = shallowRef<{ at: string; id: string }>()
const loadingMore = ref(false)
const loadMoreError = ref('')
const paginated = ref(false)
const baseComplete = ref(false)
const serverFilterActive = ref(false)
let searchTimer: ReturnType<typeof setTimeout> | undefined
let loadMoreController: AbortController | undefined
let accessController: AbortController | undefined
const deletionAbort = new AbortController()
onScopeDispose(() => {
  deletionAbort.abort()
  accessController?.abort()
})
const deleteTarget = shallowRef<Offer>()
const editTarget = shallowRef<Offer>()
const deletionCtx = computed(() =>
  client && session.value ? { client, session: session.value, signal: deletionAbort.signal } : undefined,
)
watch(
  [
    actorId,
    authenticated,
    () => permissions.value.includes('jobs.manage'),
    () => capabilities.value?.edition === 'internal',
    appeals,
    targeted,
  ],
  async ([, isAuth, canManage, isInternal, isAppeals, isTargeted]) => {
    accessController?.abort()
    accessController = undefined
    hasJobDeleteAccess.value = false
    if (!isAuth || !canManage || !isInternal || isAppeals || isTargeted || !deletionCtx.value) return
    const controller = new AbortController()
    accessController = controller
    const signal = AbortSignal.any([deletionAbort.signal, controller.signal])
    try {
      const access = await deletionAccess({ ...deletionCtx.value, signal })
      if (!signal.aborted) hasJobDeleteAccess.value = access.kinds.includes('job')
    } catch {
      if (!signal.aborted) hasJobDeleteAccess.value = false
    }
  },
  { immediate: true },
)

const searchIndex = computed(() =>
  rows.value.map((row) => ({
    row,
    titleLower: row.title.toLocaleLowerCase('de'),
    lecturersLower: [
      ...row.assigned_lecturers.map((person) => person.name.toLocaleLowerCase('de')),
      ...(lecturersByJob.value.get(row.id) ?? []).map((name) => name.toLocaleLowerCase('de')),
    ],
  })),
)

const visibleColumns = computed(() =>
  statusFilter.value === 'all' ? columns : columns.filter((column) => column === statusFilter.value),
)

function compareOffers(a: Offer, b: Offer): number {
  if (sortBy.value === 'title-asc') return deCollator.compare(a.title, b.title)
  if (sortBy.value === 'title-desc') return deCollator.compare(b.title, a.title)
  if (sortBy.value === 'capacity') return b.capacity - a.capacity || deCollator.compare(a.title, b.title)
  if (sortBy.value === 'confirmed')
    return b.confirmed_count - a.confirmed_count || deCollator.compare(a.title, b.title)
  const aMs = a.created_at ? Date.parse(a.created_at) : 0
  const bMs = b.created_at ? Date.parse(b.created_at) : 0
  if (sortBy.value === 'oldest') return aMs - bMs || deCollator.compare(a.title, b.title)
  return bMs - aMs || deCollator.compare(a.title, b.title)
}

const grouped = computed(() => {
  const result: Record<Offer['status'], Offer[]> = { draft: [], published: [], filled: [], archived: [] }
  const needle = query.value.trim().toLocaleLowerCase('de')
  const lecturerFilter = selectedLecturer.value
  const capFilter = capacityFilter.value
  for (const { row, titleLower, lecturersLower } of searchIndex.value) {
    const matchesQuery =
      !needle || titleLower.includes(needle) || lecturersLower.some((name) => name.includes(needle))
    const matchesLecturer =
      lecturerFilter === 'all' || row.assigned_lecturers.some((person) => person.id === lecturerFilter)
    const matchesCapacity =
      capFilter === 'all' ||
      (capFilter === 'open' && row.confirmed_count < row.capacity) ||
      (capFilter === 'full' && row.confirmed_count >= row.capacity) ||
      (capFilter === 'empty' && row.confirmed_count === 0)
    if (matchesQuery && matchesLecturer && matchesCapacity) result[row.status].push(row)
  }
  for (const column of columns) {
    result[column].sort(compareOffers)
  }
  return result
})

const capacityLabels: Record<Exclude<CapacityFilter, 'all'>, string> = {
  open: 'Offene Plätze',
  full: 'Voll belegt',
  empty: 'Unbesetzt',
}
const activeFilters = computed(() => {
  const pills: Array<{ key: 'query' | 'lecturer' | 'status' | 'capacity'; label: string }> = []
  if (query.value.trim()) pills.push({ key: 'query', label: `Suche: „${query.value.trim()}“` })
  if (selectedLecturer.value !== 'all') {
    const person = boardLecturers.value.find((item) => item.id === selectedLecturer.value)
    pills.push({ key: 'lecturer', label: `Dozent: ${person?.display_name ?? selectedLecturer.value}` })
  }
  if (statusFilter.value !== 'all') {
    pills.push({ key: 'status', label: `Spalte: ${jobStatus[statusFilter.value]}` })
  }
  if (capacityFilter.value !== 'all') {
    pills.push({ key: 'capacity', label: `Auslastung: ${capacityLabels[capacityFilter.value]}` })
  }
  return pills
})
function clearFilter(key: 'query' | 'lecturer' | 'status' | 'capacity') {
  if (key === 'query') query.value = ''
  else if (key === 'lecturer') selectedLecturer.value = 'all'
  else if (key === 'status') statusFilter.value = 'all'
  else capacityFilter.value = 'all'
}
function resetFilters() {
  query.value = ''
  selectedLecturer.value = 'all'
  statusFilter.value = 'all'
  capacityFilter.value = 'all'
}

const requests = shallowRef<Awaited<ReturnType<typeof pendingWithdrawals>>>()
const decisionFailed = ref(false)
let decision: { signature: string; key: string } | undefined
const draft = shallowRef<Move>()
const drag = shallowRef<Offer>()
const bulkMode = ref(false)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const nextShiftKey = ref(false)
const lastSelectedId = ref('')
const bulkDialog = shallowRef<'draft' | 'published' | 'archived' | undefined>()
const bulkDuplicateOpen = ref(false)
const bulkNotice = shallowRef<{ tone: 'success' | 'warning'; message: string }>()
const bulkDeleteOpen = ref(false)
const bulkDeleteLoading = ref(false)
const bulkDeleteError = ref('')
const bulkDeleteAck = ref(false)
const bulkDeleteConfirmText = ref('')
type BulkJobDeleteItem = {
  offer: Offer
  plan?: DeletionPlan
  status: 'pending' | 'blocked' | 'deleted' | 'denied' | 'failed'
}
const bulkDeleteItems = shallowRef<BulkJobDeleteItem[]>([])
const busy = ref(false)
const status = ref<JobError | 'loading'>()
const feedback = ref('')
const failed = ref('')
const reload = ref(0)
const filterReload = ref(0)
let scope: BoardContext | undefined
let previous: Move | undefined

function isMutableOffer(card: Offer) {
  return card.status !== 'filled' && card.can_transition && card.confirmed_count === 0
}
function isSelectableOffer(card: Offer) {
  return (
    isMutableOffer(card) ||
    Boolean(canBulkDeleteJobs.value && card.status !== 'filled' && card.confirmed_count === 0)
  )
}
const visibleOffers = computed(() => visibleColumns.value.flatMap((column) => grouped.value[column]))
const selectableVisibleOffers = computed(() => visibleOffers.value.filter(isSelectableOffer))
const selectedOffers = computed(() => rows.value.filter((row) => selectedIds.value.has(row.id)))
const bulkDraftTargets = computed(() =>
  selectedOffers.value.filter((row) => row.status !== 'draft' && isMutableOffer(row)),
)
const bulkPublishTargets = computed(() =>
  selectedOffers.value.filter((row) => row.status === 'draft' && isMutableOffer(row)),
)
const bulkArchiveTargets = computed(() =>
  selectedOffers.value.filter((row) => row.status !== 'archived' && isMutableOffer(row)),
)
const bulkDeleteTargets = computed(() =>
  selectedOffers.value.filter((row) => row.status !== 'filled' && row.confirmed_count === 0),
)
const confirmableJobDeletes = computed(() =>
  bulkDeleteItems.value.filter((item) => item.status === 'pending' && item.plan),
)
const canConfirmBulkJobDelete = computed(
  () =>
    !bulkDeleteLoading.value &&
    !busy.value &&
    confirmableJobDeletes.value.length > 0 &&
    bulkDeleteAck.value &&
    bulkDeleteConfirmText.value.trim() === 'DELETE',
)
const activeBulkTargets = computed(() => {
  if (bulkDialog.value === 'draft') return bulkDraftTargets.value
  if (bulkDialog.value === 'published') return bulkPublishTargets.value
  if (bulkDialog.value === 'archived') return bulkArchiveTargets.value
  return []
})
const bulkSkippedCount = computed(() =>
  Math.max(0, selectedOffers.value.length - activeBulkTargets.value.length),
)

async function enrichLegacyLecturers(ctx: BoardContext) {
  if (!client) return
  try {
    const map = new Map<string, string[]>()
    let cursor: { id: string; created_at: string } | undefined
    for (let pageIndex = 0; pageIndex < 4; pageIndex++) {
      const raw = await sessionRequest(
        client,
        ctx.session,
        'course_library',
        { ...courseRequest(ctx.session.user.id, cursor, true), metadata: false },
        ctx.signal,
      )
      if (ctx.signal.aborted) break
      const parsed = runLecturersSchema.safeParse(raw)
      if (!parsed.success) break
      for (const run of parsed.data) {
        for (const job of run.jobs) {
          const names = (job.job_claims ?? [])
            .filter((claim) => !claim.status || claim.status === 'confirmed')
            .map((claim) => claim.profiles?.display_name?.trim() ?? '')
            .filter(Boolean)
          if (names.length) {
            const existing = map.get(job.id) ?? []
            map.set(job.id, [...new Set([...existing, ...names])])
          }
        }
      }
      if (parsed.data.length < coursePageSize) break
      const last = parsed.data.at(-1)
      if (!last) break
      cursor = { id: last.id, created_at: last.created_at }
    }
    if (!ctx.signal.aborted) lecturersByJob.value = map
  } catch {
    // Best-effort enrichment; keep board usable without course_library access or in mocks.
  }
}

watch(query, (term) => {
  if (searchTimer) clearTimeout(searchTimer)
  const normalized = term.trim()
  if (!normalized) {
    if (debouncedQuery.value) {
      debouncedQuery.value = ''
      if (paginated.value && !(baseComplete.value && !serverFilterActive.value)) filterReload.value++
    }
    return
  }
  searchTimer = setTimeout(() => {
    if (debouncedQuery.value !== normalized) {
      debouncedQuery.value = normalized
      if (paginated.value && !(baseComplete.value && !serverFilterActive.value)) filterReload.value++
    }
  }, 250)
})

watch(selectedLecturer, () => {
  if (paginated.value && !(baseComplete.value && !serverFilterActive.value)) filterReload.value++
})

watch(
  [
    actorId,
    authenticated,
    () => permissions.value.includes('jobs.manage'),
    reload,
    filterReload,
    appeals,
    targeted,
  ],
  async ([, , , currentReload], previousValues, cleanup) => {
    const controller = new AbortController()
    cleanup(() => {
      controller.abort()
      loadMoreController?.abort()
      loadMoreController = undefined
    })
    const { signal } = controller
    const keepFacets =
      previousValues !== undefined &&
      previousValues[0] === actorId.value &&
      previousValues[1] === authenticated.value &&
      previousValues[3] === currentReload &&
      previousValues[5] === appeals.value &&
      previousValues[6] === targeted.value
    const sameScope =
      previousValues !== undefined &&
      previousValues[0] === actorId.value &&
      previousValues[1] === authenticated.value &&
      previousValues[5] === appeals.value &&
      previousValues[6] === targeted.value
    const keepStaleRows = sameScope && rows.value.length > 0
    scope = undefined
    requests.value = decision = undefined
    decisionFailed.value = false
    if (!keepStaleRows) {
      rows.value = []
      lecturersByJob.value = new Map()
    }
    if (!keepFacets) {
      boardLecturers.value = []
      baseComplete.value = false
      serverFilterActive.value = false
    }
    if (!keepStaleRows) {
      hasMore.value = false
      nextCursor.value = undefined
    }
    loadingMore.value = false
    loadMoreError.value = ''
    draft.value = drag.value = previous = undefined
    if (!sameScope) {
      selectedIds.value = new Set()
    }
    bulkDialog.value = undefined
    failed.value = ''
    busy.value = false
    if (appeals.value || targeted.value) {
      refreshing.value = false
      return
    }
    if (!client || !authenticated.value || !session.value || !permissions.value.includes('jobs.manage')) {
      rows.value = []
      refreshing.value = false
      status.value = 'denied'
      return
    }
    scope = { client, session: session.value, permissions: permissions.value, signal }
    if (keepStaleRows) {
      refreshing.value = true
    } else {
      status.value = 'loading'
    }
    const isReload = previousValues !== undefined && previousValues[3] !== currentReload
    const hasServerFilter = Boolean(debouncedQuery.value || selectedLecturer.value !== 'all')
    const applyPage = (page: Awaited<ReturnType<typeof readBoardPage>>) => {
      if (signal.aborted) return
      paginated.value = true
      rows.value = page.items
      hasMore.value = page.has_more
      if (!hasServerFilter) {
        serverFilterActive.value = false
        baseComplete.value = !page.has_more
      } else {
        serverFilterActive.value = true
        baseComplete.value = false
      }
      nextCursor.value =
        page.has_more && page.next_before_at && page.next_before_id
          ? { at: page.next_before_at, id: page.next_before_id }
          : undefined
      if (page.lecturers.length || !keepFacets) boardLecturers.value = page.lecturers
      status.value = undefined
    }
    try {
      try {
        const page = await readBoardPage(
          scope,
          {
            limit: boardPageLimit,
            search: debouncedQuery.value || null,
            lecturer_id: selectedLecturer.value === 'all' ? null : selectedLecturer.value,
            include_lecturers: !keepFacets,
          },
          {
            force: isReload,
            onBackgroundUpdate: (fresh) => {
              applyPage(fresh)
              refreshing.value = false
            },
          },
        )
        applyPage(page)
      } catch {
        if (signal.aborted) return
        // Graceful fallback when running against an older backend or mock that only stubs job_board.
        paginated.value = false
        baseComplete.value = false
        serverFilterActive.value = false
        hasMore.value = false
        nextCursor.value = undefined
        const list = await readBoard(scope, {
          force: isReload,
          onBackgroundUpdate: (fresh) => {
            if (!signal.aborted) {
              rows.value = fresh
              refreshing.value = false
            }
          },
        })
        if (!signal.aborted) {
          rows.value = list
          status.value = undefined
          void enrichLegacyLecturers(scope)
        }
      }
    } catch (error) {
      if (!signal.aborted) {
        const mapped = jobError(error)
        if (keepStaleRows && mapped !== 'denied') {
          bulkNotice.value = {
            tone: 'warning',
            message: 'Aktualisierung fehlgeschlagen. Vorheriger Stand wird weiterhin angezeigt.',
          }
        } else {
          rows.value = []
          status.value = mapped
        }
      }
    } finally {
      if (!signal.aborted) refreshing.value = false
    }
  },
  { immediate: true, flush: 'sync' },
)

async function loadMore() {
  const ctx = scope
  const cursor = nextCursor.value
  if (!ctx || !paginated.value || !hasMore.value || !cursor || loadingMore.value || busy.value) return
  loadMoreController?.abort()
  const controller = new AbortController()
  loadMoreController = controller
  loadingMore.value = true
  loadMoreError.value = ''
  try {
    const page = await readBoardPage(
      { ...ctx, signal: AbortSignal.any([ctx.signal, controller.signal]) },
      {
        limit: boardPageLimit,
        before_at: cursor.at,
        before_id: cursor.id,
        search: debouncedQuery.value || null,
        lecturer_id: selectedLecturer.value === 'all' ? null : selectedLecturer.value,
        include_lecturers: false,
      },
    )
    if (controller.signal.aborted || ctx.signal.aborted) return
    const existing = new Set(rows.value.map((row) => row.id))
    const appended = page.items.filter((row) => !existing.has(row.id))
    rows.value = [...rows.value, ...appended]
    hasMore.value = page.has_more
    if (!serverFilterActive.value && !page.has_more) baseComplete.value = true
    nextCursor.value =
      page.has_more && page.next_before_at && page.next_before_id
        ? { at: page.next_before_at, id: page.next_before_id }
        : undefined
  } catch {
    if (!controller.signal.aborted && !ctx.signal.aborted) {
      loadMoreError.value = 'Weitere Aufträge konnten nicht geladen werden.'
    }
  } finally {
    if (loadMoreController === controller) {
      loadMoreController = undefined
      loadingMore.value = false
    }
  }
}

async function openRequests() {
  const ctx = scope
  if (!ctx || busy.value || draft.value) return
  busy.value = true
  feedback.value = ''
  decisionFailed.value = false
  try {
    const list = await pendingWithdrawals(ctx)
    if (!ctx.signal.aborted) requests.value = list
  } catch {
    if (!ctx.signal.aborted) feedback.value = 'Rückgaben nicht verfügbar.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function decide(row: WithdrawalCase, approve: boolean, reason: string) {
  const ctx = scope
  if (!ctx || busy.value || !requests.value?.items.includes(row)) return
  const signature = JSON.stringify([row.id, approve, reason.trim()])
  if (decision?.signature !== signature) decision = { signature, key: crypto.randomUUID() }
  busy.value = true
  decisionFailed.value = false
  try {
    await decideWithdrawal(ctx, row, approve, reason, decision.key)
    if (ctx.signal.aborted) return
    invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    feedback.value = approve ? 'Rückgabe genehmigt.' : 'Rückgabe abgelehnt.'
    reload.value++
  } catch {
    if (!ctx.signal.aborted) decisionFailed.value = true
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function move(card: Offer, target: string) {
  if (
    !scope ||
    busy.value ||
    draft.value ||
    !rows.value.includes(card) ||
    card.status === target ||
    target === 'filled'
  )
    return
  draft.value = moveRequest(card, target, previous)
  drag.value = undefined
  feedback.value = failed.value = ''
}
async function confirm() {
  const selected = draft.value
  const ctx = scope
  if (!ctx || ctx.signal.aborted || !selected || busy.value) return
  previous = selected
  busy.value = true
  failed.value = ''
  try {
    await transition(ctx, selected)
    if (ctx.signal.aborted) return
    invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    feedback.value = selected.offer.title + ' · ' + jobStatus[selected.target]
    reload.value++
  } catch (error) {
    if (ctx.signal.aborted) return
    if (jobError(error) === 'denied') {
      rows.value = []
      draft.value = undefined
      status.value = 'denied'
    } else failed.value = 'Änderung nicht bestätigt. Bitte prüfe die aktuelle Version.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function duplicateOffer(card: Offer) {
  const ctx = scope
  if (!ctx || ctx.signal.aborted || busy.value || draft.value) return
  busy.value = true
  feedback.value = ''
  failed.value = ''
  bulkNotice.value = undefined
  try {
    const rawLifecycle = await sessionRequest(
      ctx.client,
      ctx.session,
      'job_lifecycle',
      { p_job_id: card.id },
      ctx.signal,
    )
    const lifecycle = jobLifecycleDuplicateSchema.parse(rawLifecycle)
    if (lifecycle.can_duplicate === false) {
      bulkNotice.value = {
        tone: 'warning',
        message: 'Dieser Auftrag kann derzeit nicht dupliziert werden.',
      }
      return
    }
    const receipt = await sessionRequest(
      ctx.client,
      ctx.session,
      'manage_job_offer',
      {
        p_job_id: card.id,
        p_expected_version: lifecycle.version,
        p_action: 'duplicate',
        p_payload: {},
        p_request_id: crypto.randomUUID(),
      },
      ctx.signal,
    )
    const nextId = z.uuid().parse(receipt)
    if (nextId === card.id) throw new Error('duplicate_conflict')
    if (ctx.signal.aborted) return
    invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    feedback.value = `${card.title} dupliziert.`
    reload.value++
  } catch {
    if (!ctx.signal.aborted) {
      bulkNotice.value = {
        tone: 'warning',
        message: `Duplizieren von „${card.title}“ fehlgeschlagen.`,
      }
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function removeOffer(card: Offer) {
  if (!canBulkDeleteJobs.value || busy.value || !deletionCtx.value) return
  deleteTarget.value = card
}
function onSingleDeleted() {
  const label = deleteTarget.value?.title
  deleteTarget.value = undefined
  invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  feedback.value = label ? `„${label}“ wurde endgültig gelöscht.` : 'Auftrag endgültig gelöscht.'
  reload.value++
}
function editOffer(card: Offer) {
  if (busy.value || draft.value || card.status === 'archived') return
  editTarget.value = card
}
function onCardEdited() {
  const label = editTarget.value?.title
  editTarget.value = undefined
  invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  feedback.value = label ? `„${label}“ gespeichert.` : 'Auftrag gespeichert.'
  reload.value++
}
function exportBoardCsv(onlySelected = false) {
  const source = onlySelected ? selectedOffers.value : visibleOffers.value
  if (!source.length) return
  const exportRows = source.map((row) => {
    const mapped = lecturersByJob.value.get(row.id)
    const lecturers = mapped?.length
      ? mapped
      : row.assigned_lecturers.map((person) => person.name).filter(Boolean)
    return [
      row.title,
      jobStatus[row.status],
      `${row.confirmed_count} von ${row.capacity}`,
      lecturers.join(', '),
      row.id,
    ]
  })
  downloadCsv(
    onlySelected ? 'luminovia-auftragsboard-auswahl.csv' : 'luminovia-auftragsboard.csv',
    ['Titel', 'Status', 'Kapazität', 'Dozenten', 'Auftrags-ID'],
    exportRows,
  )
}
async function executeBulkDuplicate() {
  const ctx = scope
  const targets = [...selectedOffers.value]
  if (!ctx || ctx.signal.aborted || busy.value || draft.value || !targets.length) return
  busy.value = true
  feedback.value = ''
  failed.value = ''
  bulkNotice.value = undefined
  let duplicated = 0
  let failedCount = 0
  try {
    for (const card of targets) {
      if (ctx.signal.aborted) return
      try {
        const rawLifecycle = await sessionRequest(
          ctx.client,
          ctx.session,
          'job_lifecycle',
          { p_job_id: card.id },
          ctx.signal,
        )
        const lifecycle = jobLifecycleDuplicateSchema.parse(rawLifecycle)
        if (lifecycle.can_duplicate === false) {
          failedCount++
          continue
        }
        const receipt = await sessionRequest(
          ctx.client,
          ctx.session,
          'manage_job_offer',
          {
            p_job_id: card.id,
            p_expected_version: lifecycle.version,
            p_action: 'duplicate',
            p_payload: {},
            p_request_id: crypto.randomUUID(),
          },
          ctx.signal,
        )
        const nextId = z.uuid().parse(receipt)
        if (nextId === card.id) throw new Error('duplicate_conflict')
        duplicated++
      } catch {
        failedCount++
      }
    }
    if (ctx.signal.aborted) return
    selectedIds.value = new Set()
    if (duplicated > 0) {
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    }
    if (failedCount === 0) {
      bulkNotice.value = {
        tone: 'success',
        message: `${duplicated} ${duplicated === 1 ? 'Auftrag' : 'Aufträge'} dupliziert.`,
      }
    } else {
      bulkNotice.value = {
        tone: 'warning',
        message: `${duplicated} dupliziert, ${failedCount} übersprungen oder fehlgeschlagen.`,
      }
    }
    if (duplicated > 0) reload.value++
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function toggleSelect(id: string) {
  const shift = nextShiftKey.value
  nextShiftKey.value = false
  const ids = selectableVisibleOffers.value.map((row) => row.id)
  const next = new Set(selectedIds.value)
  if (shift && lastSelectedId.value && ids.includes(lastSelectedId.value) && ids.includes(id)) {
    const a = ids.indexOf(lastSelectedId.value)
    const b = ids.indexOf(id)
    const [start, end] = a < b ? [a, b] : [b, a]
    const shouldSelect = !next.has(id)
    for (const itemId of ids.slice(start, end + 1)) {
      if (shouldSelect) next.add(itemId)
      else next.delete(itemId)
    }
  } else if (next.has(id)) {
    next.delete(id)
  } else {
    next.add(id)
  }
  lastSelectedId.value = id
  selectedIds.value = next
}
function selectAllVisible() {
  selectedIds.value = new Set(selectableVisibleOffers.value.map((row) => row.id))
}
function selectColumn(column: Offer['status']) {
  const columnIds = grouped.value[column].filter(isSelectableOffer).map((row) => row.id)
  if (!columnIds.length) return
  const next = new Set(selectedIds.value)
  const allSelected = columnIds.every((id) => next.has(id))
  for (const id of columnIds) {
    if (allSelected) next.delete(id)
    else next.add(id)
  }
  selectedIds.value = next
}
function clearSelection() {
  selectedIds.value = new Set()
  bulkDialog.value = undefined
}
function openBulkDialog(target: 'draft' | 'published' | 'archived') {
  if (busy.value || draft.value) return
  const count =
    target === 'draft'
      ? bulkDraftTargets.value.length
      : target === 'published'
        ? bulkPublishTargets.value.length
        : bulkArchiveTargets.value.length
  if (!count) return
  bulkDialog.value = target
}
async function openBulkDeleteJobs() {
  const ctx = scope
  if (!ctx || !canBulkDeleteJobs.value || busy.value || !bulkDeleteTargets.value.length) return
  bulkDeleteOpen.value = true
  bulkDeleteLoading.value = true
  bulkDeleteError.value = ''
  bulkDeleteAck.value = false
  bulkDeleteConfirmText.value = ''
  bulkDeleteItems.value = []
  const results: BulkJobDeleteItem[] = []
  try {
    for (const offer of bulkDeleteTargets.value) {
      if (ctx.signal.aborted) return
      try {
        const plan = await previewEntityDeletion(
          { client: ctx.client, session: ctx.session, signal: ctx.signal },
          'job',
          offer.id,
        )
        if (!plan.can_confirm || plan.blockers.length > 0) {
          results.push({ offer, plan, status: 'blocked' })
        } else {
          results.push({ offer, plan, status: 'pending' })
        }
      } catch (error) {
        results.push({
          offer,
          status: jobError(error) === 'denied' ? 'denied' : 'failed',
        })
      }
    }
    if (!ctx.signal.aborted) bulkDeleteItems.value = results
  } finally {
    if (!ctx.signal.aborted) bulkDeleteLoading.value = false
  }
}
async function executeBulkDeleteJobs() {
  const ctx = scope
  if (!ctx || !canConfirmBulkJobDelete.value || busy.value) return
  busy.value = true
  bulkNotice.value = undefined
  bulkDeleteError.value = ''
  const next = bulkDeleteItems.value.map((item) => ({ ...item }))
  let deleted = 0
  let failedCount = 0
  try {
    for (const item of next) {
      if (ctx.signal.aborted) return
      if (item.status !== 'pending' || !item.plan) continue
      try {
        const attempt = buildDeletionAttempt(
          item.plan,
          item.offer.id,
          bulkDeleteAck.value,
          bulkDeleteConfirmText.value,
        )
        const receipt = await confirmEntityDeletion(
          { client: ctx.client, session: ctx.session, signal: ctx.signal },
          'job',
          attempt,
        )
        if (receipt.status === 'completed') {
          item.status = 'deleted'
          deleted++
        } else {
          item.status = 'failed'
          failedCount++
        }
      } catch {
        item.status = 'failed'
        failedCount++
      }
    }
    if (ctx.signal.aborted) return
    bulkDeleteItems.value = next
    if (deleted > 0) {
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    }
    if (failedCount === 0) {
      bulkDeleteOpen.value = false
      selectedIds.value = new Set()
      bulkNotice.value = {
        tone: 'success',
        message: `${deleted} ${deleted === 1 ? 'Auftrag' : 'Aufträge'} endgültig gelöscht.`,
      }
    } else {
      bulkDeleteError.value = `${deleted} gelöscht, ${failedCount} fehlgeschlagen oder ausstehend.`
      bulkNotice.value = {
        tone: 'warning',
        message: `${deleted} gelöscht, ${failedCount} fehlgeschlagen oder ausstehend.`,
      }
    }
    if (deleted > 0) reload.value++
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function executeBulkAction() {
  const target = bulkDialog.value
  const ctx = scope
  if (!ctx || ctx.signal.aborted || !target || busy.value) return
  const targets = [...activeBulkTargets.value]
  if (!targets.length) {
    bulkDialog.value = undefined
    return
  }
  busy.value = true
  feedback.value = ''
  failed.value = ''
  bulkNotice.value = undefined
  let succeeded = 0
  let failedCount = 0
  let denied = false
  try {
    let prefetchedBoard: Offer[] | undefined
    try {
      prefetchedBoard = await readBoard(ctx, { force: true })
    } catch (error) {
      if (ctx.signal.aborted) return
      if (jobError(error) === 'denied') {
        denied = true
      } else {
        failedCount = targets.length
      }
    }
    if (!denied && prefetchedBoard) {
      for (const offer of targets) {
        if (ctx.signal.aborted) return
        try {
          await transition(ctx, moveRequest(offer, target), prefetchedBoard)
          succeeded++
        } catch (error) {
          if (ctx.signal.aborted) return
          if (jobError(error) === 'denied') {
            denied = true
            break
          }
          failedCount++
        }
      }
    }
    if (ctx.signal.aborted) return
    bulkDialog.value = undefined
    selectedIds.value = new Set()
    if (denied) {
      rows.value = []
      draft.value = undefined
      status.value = 'denied'
      return
    }
    if (succeeded > 0) {
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    }
    const targetLabel = jobStatus[target]
    if (failedCount === 0) {
      bulkNotice.value = {
        tone: 'success',
        message: `${succeeded} ${succeeded === 1 ? 'Auftrag' : 'Aufträge'} auf „${targetLabel}“ gesetzt.`,
      }
    } else {
      bulkNotice.value = {
        tone: 'warning',
        message: `${succeeded} erfolgreich, ${failedCount} fehlgeschlagen (Zielstatus: ${targetLabel}).`,
      }
    }
    reload.value++
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
watch(bulkMode, (enabled) => {
  if (!enabled) clearSelection()
})
watch(
  [actorId, authenticated],
  () => {
    if (searchTimer) clearTimeout(searchTimer)
    query.value = debouncedQuery.value = feedback.value = loadMoreError.value = bulkDeleteError.value = ''
    selectedLecturer.value = 'all'
    statusFilter.value = 'all'
    capacityFilter.value = 'all'
    sortBy.value = 'newest'
    refreshing.value = false
    bulkMode.value = false
    selectedIds.value = new Set()
    lastSelectedId.value = ''
    bulkDialog.value = undefined
    bulkNotice.value = undefined
    deleteTarget.value = undefined
    editTarget.value = undefined
  },
  { flush: 'sync' },
)
onScopeDispose(() => {
  if (searchTimer) clearTimeout(searchTimer)
  loadMoreController?.abort()
})
</script>
<template>
  <JobAppeals v-if="appeals" />
  <JobBoardTarget v-else-if="targeted" :key="route.fullPath" />
  <div v-else class="flex min-w-0 items-start gap-5">
    <section class="grid min-w-0 flex-1 gap-4">
      <JobBoardHeader
        v-model:query="query"
        v-model:bulk-mode="bulkMode"
        :show-actions="!status"
        :busy="busy"
        :has-draft="!!draft"
        :loading="status === 'loading'"
        @open-requests="openRequests"
        @export-csv="exportBoardCsv(false)"
        @reload="
          () => {
            bulkNotice = undefined
            reload++
          }
        "
      />
      <div v-if="!status" class="grid min-w-0 gap-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="sm:hidden">
            <Popover align="start" class="grid w-72 gap-2.5">
              <template #trigger>
                <Button type="button" variant="outline" size="sm" shape="pill">
                  <SlidersHorizontal class="size-3.5" aria-hidden="true" />
                  Filter &amp; Sortierung
                  <Badge v-if="activeFilters.length" variant="secondary" class="px-1.5 py-0 text-[0.65rem]">
                    {{ activeFilters.length }}
                  </Badge>
                </Button>
              </template>
              <label
                v-if="boardLecturers.length"
                class="grid gap-1 text-xs font-medium text-muted-foreground"
              >
                Dozent
                <Select v-model="selectedLecturer" aria-label="Dozent filtern (mobil)">
                  <option value="all">Alle Dozenten</option>
                  <option v-for="person in boardLecturers" :key="person.id" :value="person.id">
                    {{ person.display_name }}
                  </option>
                </Select>
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Spalte
                <Select v-model="statusFilter" aria-label="Spalte filtern (mobil)">
                  <option value="all">Alle Spalten</option>
                  <option v-for="column in columns" :key="column" :value="column">
                    {{ jobStatus[column] }}
                  </option>
                </Select>
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Auslastung
                <Select v-model="capacityFilter" aria-label="Auslastung filtern (mobil)">
                  <option value="all">Alle Auslastungen</option>
                  <option value="open">Offene Plätze</option>
                  <option value="full">Voll belegt</option>
                  <option value="empty">Unbesetzt</option>
                </Select>
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                Sortierung
                <Select v-model="sortBy" aria-label="Sortierung (mobil)">
                  <option value="newest">Neueste zuerst</option>
                  <option value="oldest">Älteste zuerst</option>
                  <option value="title-asc">Titel (A–Z)</option>
                  <option value="title-desc">Titel (Z–A)</option>
                  <option value="capacity">Kapazität</option>
                  <option value="confirmed">Meiste Zusagen</option>
                </Select>
              </label>
            </Popover>
          </div>
          <div class="hidden min-w-0 flex-wrap items-center gap-2 sm:flex">
            <Select
              v-if="boardLecturers.length"
              v-model="selectedLecturer"
              class="w-auto min-w-40 max-w-full sm:max-w-56"
              aria-label="Dozent filtern"
            >
              <option value="all">Alle Dozenten</option>
              <option v-for="person in boardLecturers" :key="person.id" :value="person.id">
                {{ person.display_name }}
              </option>
            </Select>
            <Select
              v-model="statusFilter"
              class="w-auto min-w-40 max-w-full sm:max-w-56"
              aria-label="Spalte filtern"
            >
              <option value="all">Alle Spalten</option>
              <option v-for="column in columns" :key="column" :value="column">
                {{ jobStatus[column] }}
              </option>
            </Select>
            <Select
              v-model="capacityFilter"
              class="w-auto min-w-40 max-w-full sm:max-w-56"
              aria-label="Auslastung filtern"
            >
              <option value="all">Alle Auslastungen</option>
              <option value="open">Offene Plätze</option>
              <option value="full">Voll belegt</option>
              <option value="empty">Unbesetzt</option>
            </Select>
            <Select v-model="sortBy" class="w-auto min-w-40 max-w-full sm:max-w-56" aria-label="Sortierung">
              <option value="newest">Neueste zuerst</option>
              <option value="oldest">Älteste zuerst</option>
              <option value="title-asc">Titel (A–Z)</option>
              <option value="title-desc">Titel (Z–A)</option>
              <option value="capacity">Kapazität</option>
              <option value="confirmed">Meiste Zusagen</option>
            </Select>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <Badge v-if="refreshing" variant="secondary" role="status">Wird aktualisiert …</Badge>
            <span
              v-if="paginated"
              class="rounded-full bg-card/80 px-3 py-1.5 text-xs font-semibold tabular-nums text-muted-foreground ring-1 ring-hairline/80"
              aria-live="polite"
            >
              {{ rows.length }} Aufträge geladen{{ hasMore ? ' · weitere beim Scrollen' : '' }}
            </span>
          </div>
        </div>
        <div v-if="activeFilters.length" class="flex flex-wrap items-center gap-2">
          <Button
            v-for="pill in activeFilters"
            :key="pill.key"
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            class="h-7 gap-1 px-2.5 text-xs"
            @click="clearFilter(pill.key)"
          >
            {{ pill.label }}
            <X class="size-3" aria-hidden="true" />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            shape="pill"
            class="h-7 px-2.5 text-xs"
            @click="resetFilters"
          >
            Filter zurücksetzen
          </Button>
        </div>
      </div>
      <div
        v-if="!status && bulkMode"
        role="region"
        aria-label="Mehrfachauswahl-Aktionen"
        class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-primary/30 bg-card px-4 py-3 shadow-xs"
      >
        <span class="text-sm font-semibold tabular-nums">
          {{ selectedIds.size }} {{ selectedIds.size === 1 ? 'Auftrag' : 'Aufträge' }} ausgewählt
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || !selectableVisibleOffers.length"
            @click="selectAllVisible"
          >
            Alle sichtbaren auswählen
          </Button>
          <Button
            variant="brand"
            size="sm"
            shape="pill"
            :disabled="busy || !bulkPublishTargets.length"
            @click="openBulkDialog('published')"
          >
            Entwürfe veröffentlichen ({{ bulkPublishTargets.length }})
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || !bulkDraftTargets.length"
            @click="openBulkDialog('draft')"
          >
            Auf Entwurf setzen ({{ bulkDraftTargets.length }})
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || !bulkArchiveTargets.length"
            @click="openBulkDialog('archived')"
          >
            Archivieren ({{ bulkArchiveTargets.length }})
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || !selectedOffers.length"
            @click="bulkDuplicateOpen = true"
          >
            <Copy class="size-3.5" aria-hidden="true" />
            Duplizieren ({{ selectedOffers.length }})
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || !selectedOffers.length"
            @click="exportBoardCsv(true)"
          >
            <Download class="size-3.5" aria-hidden="true" />
            Auswahl CSV ({{ selectedOffers.length }})
          </Button>
          <Button
            v-if="canBulkDeleteJobs"
            variant="outline"
            size="sm"
            shape="pill"
            class="text-danger hover:border-danger/60 hover:bg-danger/10"
            :disabled="busy || !bulkDeleteTargets.length"
            @click="openBulkDeleteJobs"
          >
            Endgültig löschen ({{ bulkDeleteTargets.length }})
          </Button>
          <Button
            variant="ghost"
            size="sm"
            shape="pill"
            :disabled="busy || selectedIds.size === 0"
            @click="clearSelection"
          >
            Auswahl leeren
          </Button>
        </div>
      </div>
      <Alert v-if="feedback" tone="success">{{ feedback }}</Alert>
      <Alert v-if="bulkNotice" :tone="bulkNotice.tone">{{ bulkNotice.message }}</Alert>
      <AsyncState
        v-if="status"
        :state="status"
        :variant="status === 'loading' ? 'kanban' : undefined"
        :count="status === 'loading' ? 4 : undefined"
        :class="status === 'loading' ? '[&>.grid]:xl:grid-cols-4' : undefined"
        @retry="reload++"
      />
      <template v-else>
        <div
          :class="
            visibleColumns.length === 1
              ? 'grid min-w-0 max-w-2xl gap-4'
              : 'grid min-w-0 gap-4 md:grid-cols-2 xl:grid-cols-4'
          "
          @pointerdown.capture="nextShiftKey = $event.shiftKey"
        >
          <JobBoardColumn
            v-for="column in visibleColumns"
            :key="column"
            :status="column"
            :cards="grouped[column]"
            :busy="busy || !!draft"
            :drag="drag"
            :lecturers="lecturersByJob"
            :bulk-mode="bulkMode"
            :can-bulk-delete="canBulkDeleteJobs"
            :selected-ids="selectedIds"
            @move="move"
            @drag="drag = $event"
            @drop="drag && move(drag, $event)"
            @toggle-select="toggleSelect"
            @select-column="selectColumn"
            @edit="editOffer"
            @duplicate="duplicateOffer"
            @remove="removeOffer"
          />
        </div>
        <Alert
          v-if="loadMoreError"
          tone="destructive"
          class="flex flex-wrap items-center justify-between gap-2"
        >
          <span>{{ loadMoreError }}</span>
          <Button variant="outline" size="sm" shape="pill" :disabled="loadingMore" @click="loadMore">
            Erneut versuchen
          </Button>
        </Alert>
        <AsyncState v-if="loadingMore" state="loading" variant="rows" :count="2" />
        <InfiniteSentinel v-if="hasMore && !loadingMore && !loadMoreError" @visible="loadMore" />
      </template>
    </section>
    <JobWithdrawals
      v-if="requests"
      :items="requests.items"
      :limited="requests.limited"
      :busy="busy"
      :failed="decisionFailed"
      @decide="decide"
      @close="requests = undefined"
    />
    <JobMoveInspector
      :draft="draft"
      :busy="busy"
      :failed="failed"
      @close="draft = undefined"
      @reload="reload++"
      @confirm="confirm"
    />
    <JobDirectEditDialog
      v-if="editTarget"
      :open="!!editTarget"
      :job-id="editTarget.id"
      :job-title="editTarget.title"
      @update:open="!$event && (editTarget = undefined)"
      @saved="onCardEdited"
    />
    <PermanentDeletionDialog
      v-if="deleteTarget && deletionCtx"
      :open="!!deleteTarget"
      :ctx="deletionCtx"
      kind="job"
      :target-id="deleteTarget.id"
      :target-label="deleteTarget.title || 'Auftrag'"
      @update:open="!$event && (deleteTarget = undefined)"
      @deleted="onSingleDeleted"
    />
    <Dialog
      :open="!!bulkDialog"
      :title="
        bulkDialog === 'published'
          ? 'Entwürfe veröffentlichen'
          : bulkDialog === 'draft'
            ? 'Auf Entwurf zurücksetzen'
            : 'Aufträge archivieren'
      "
      :description="bulkDialog ? 'Zielstatus: ' + jobStatus[bulkDialog] : undefined"
      @update:open="!$event && !busy && (bulkDialog = undefined)"
    >
      <div v-if="bulkDialog" class="space-y-3 text-sm">
        <p>
          <strong>{{ activeBulkTargets.length }}</strong>
          {{ activeBulkTargets.length === 1 ? 'Auftrag wird' : 'Aufträge werden' }} auf
          <strong>„{{ jobStatus[bulkDialog] }}“</strong> gesetzt.
        </p>
        <p v-if="bulkSkippedCount > 0" class="text-xs text-muted-foreground">
          {{ bulkSkippedCount }}
          {{ bulkSkippedCount === 1 ? 'ausgewählter Auftrag wird' : 'ausgewählte Aufträge werden' }}
          übersprungen (nicht änderbar oder bereits im unpassenden Status).
        </p>
        <ul
          class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline/70 bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="offer in activeBulkTargets.slice(0, 8)" :key="offer.id" class="truncate">
            {{ offer.title }}
          </li>
          <li v-if="activeBulkTargets.length > 8" class="text-muted-foreground">
            + {{ activeBulkTargets.length - 8 }} weitere
          </li>
        </ul>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="ghost" :disabled="busy" @click="bulkDialog = undefined">Abbrechen</Button>
          <Button
            :variant="bulkDialog === 'published' ? 'brand' : 'default'"
            :disabled="busy || !activeBulkTargets.length"
            @click="executeBulkAction"
          >
            {{
              bulkDialog === 'published'
                ? 'Entwürfe veröffentlichen'
                : bulkDialog === 'draft'
                  ? 'Auf Entwurf setzen'
                  : 'Aufträge archivieren'
            }}
          </Button>
        </div>
      </template>
    </Dialog>
    <Dialog
      :open="bulkDuplicateOpen"
      title="Aufträge duplizieren"
      :description="`${selectedOffers.length} ausgewählte Aufträge werden als Entwurf dupliziert.`"
      @update:open="!$event && !busy && (bulkDuplicateOpen = false)"
    >
      <div class="space-y-3 text-sm">
        <p>
          <strong>{{ selectedOffers.length }}</strong>
          {{ selectedOffers.length === 1 ? 'Auftrag wird' : 'Aufträge werden' }} dupliziert.
        </p>
        <ul
          class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline/70 bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="offer in selectedOffers.slice(0, 8)" :key="offer.id" class="truncate">
            {{ offer.title }}
          </li>
          <li v-if="selectedOffers.length > 8" class="text-muted-foreground">
            + {{ selectedOffers.length - 8 }} weitere
          </li>
        </ul>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="ghost" :disabled="busy" @click="bulkDuplicateOpen = false">Abbrechen</Button>
          <Button
            :disabled="busy || !selectedOffers.length"
            @click="
              () => {
                bulkDuplicateOpen = false
                void executeBulkDuplicate()
              }
            "
          >
            Duplizieren bestätigen
          </Button>
        </div>
      </template>
    </Dialog>
    <Dialog
      :open="bulkDeleteOpen"
      class="max-h-[90dvh] w-[min(46rem,calc(100%-2rem))]"
      title="Aufträge endgültig löschen"
      description="Prüfung und schrittweise Entfernung ungebuchter Aufträge (Entwurf, veröffentlicht oder archiviert)."
      @update:open="!$event && !busy && (bulkDeleteOpen = false)"
    >
      <div class="grid gap-4 text-sm">
        <AsyncState v-if="bulkDeleteLoading" state="loading" />
        <template v-else>
          <Alert v-if="bulkDeleteError" tone="warning">{{ bulkDeleteError }}</Alert>
          <ul class="grid max-h-60 gap-2 overflow-y-auto">
            <li
              v-for="item in bulkDeleteItems"
              :key="item.offer.id"
              class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3"
            >
              <span class="min-w-0 font-medium wrap-anywhere">{{ item.offer.title }}</span>
              <Badge
                :variant="
                  item.status === 'pending'
                    ? 'warning'
                    : item.status === 'deleted'
                      ? 'success'
                      : 'destructive'
                "
              >
                {{
                  item.status === 'pending'
                    ? 'Löschbar'
                    : item.status === 'deleted'
                      ? 'Gelöscht'
                      : item.status === 'blocked'
                        ? 'Blockiert'
                        : item.status === 'denied'
                          ? 'Kein Zugriff'
                          : 'Fehlgeschlagen'
                }}
              </Badge>
            </li>
          </ul>
          <div v-if="confirmableJobDeletes.length" class="grid gap-3">
            <Alert tone="destructive">
              {{ confirmableJobDeletes.length }}
              {{ confirmableJobDeletes.length === 1 ? 'Auftrag wird' : 'Aufträge werden' }}
              unwiderruflich gelöscht.
            </Alert>
            <Checkbox v-model="bulkDeleteAck" :disabled="busy">
              Ich verstehe, dass diese Löschung unwiderruflich ist.
            </Checkbox>
            <label class="grid gap-1 text-xs text-muted-foreground">
              Zur Bestätigung DELETE eingeben
              <Input
                v-model="bulkDeleteConfirmText"
                placeholder="DELETE"
                autocomplete="off"
                autocapitalize="off"
                :spellcheck="false"
                :disabled="busy"
              />
            </label>
          </div>
          <Alert v-else tone="info">Keiner der ausgewählten Aufträge ist derzeit löschbar.</Alert>
        </template>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="busy" @click="bulkDeleteOpen = false">Schließen</Button>
          <Button
            v-if="confirmableJobDeletes.length"
            variant="destructive"
            :disabled="!canConfirmBulkJobDelete"
            @click="executeBulkDeleteJobs"
          >
            {{ confirmableJobDeletes.length }} endgültig löschen
          </Button>
        </div>
      </template>
    </Dialog>
  </div>
</template>
