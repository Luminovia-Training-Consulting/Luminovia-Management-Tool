<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onScopeDispose, provide, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { applyArchive, archiveRows } from '~/lib/course-archive'
import { courseRpc } from '~/lib/course-request'
import { portableExport, saveJson } from '~/lib/exchange-export'
import {
  courseFailure,
  coursePage,
  coursePageSize,
  courseRequest,
  courseFacetOptions,
  extractBundledReadiness,
  filterCourses,
  indexCourse,
  sortCourses,
  type CourseEntry,
  type CourseFailure,
  type CourseSortKey,
  type CourseSummary,
} from '~/lib/course-library'
import {
  buildDeletionAttempt,
  confirmEntityDeletion,
  deletionFailure,
  type DeletionPlan,
} from '~/lib/entity-removal'
import { deCollator, getNumberFormatter } from '~/lib/format-cache'
import { sessionRequest } from '~/lib/order-request'
import {
  fetchPortalQuery,
  invalidateDomainQueries,
  portalQueryClient,
  portalQueryKey,
} from '~/lib/query-client'
import {
  BUSY_RETRY_DELAYS_MS,
  RPC_TIMEOUT_MS,
  isAuthTokenError,
  resolveCurrentSession,
  shouldRetryBusyRpc,
  sleepAbortable,
} from '~/lib/scoped-rpc'
import {
  deleteFilterPreset,
  loadFilterPresets,
  saveFilterPreset,
  type FilterPreset,
} from '~/lib/saved-presets'
import {
  courseCardReadinessLimit,
  courseCardReadinessListSchema,
  type CourseCardReadiness,
} from '~/lib/course-readiness'
import CourseDirectoryCard from '~/components/organisms/CourseDirectoryCard.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'

type ServerFacets = {
  lecturers: { id: string; display_name: string }[]
  companies: { id: string; name: string }[]
}

const serverFacetsSchema = z.object({
  lecturers: z.array(z.object({ id: z.uuid(), display_name: z.string() })).max(500),
  companies: z.array(z.object({ id: z.uuid(), name: z.string() })).max(500),
})

const batchDeletionPlanSchema = z.object({
  plan_id: z.uuid(),
  id: z.uuid(),
  kind: z.literal('course_run'),
  label: z.string(),
  expires_at: z.iso.datetime({ offset: true }),
  can_confirm: z.boolean(),
  blockers: z.array(z.object({ kind: z.string(), count: z.int().nonnegative() })),
  counts: z.record(z.string(), z.int().nonnegative()),
})
const batchDeletionResponseSchema = z.array(batchDeletionPlanSchema.nullable()).max(10)

const readinessKey = Symbol.for('luminovia.courseReadinessMap')
const countFormatter = getNumberFormatter('de-DE', { maximumFractionDigits: 0 })

const props = defineProps<{
  actor?: string
  selected: string
  canPlan: boolean
  showActions?: boolean
  refreshTick: number
  templateFilter?: string
}>()

const emit = defineEmits<{
  refresh: []
  select: [id: string]
  quickEdit: [id: string]
  quickDelete: [id: string]
  clearTemplate: []
}>()

const portal = usePortal()
const config = useRuntimeConfig().public
const { session, permissions } = usePortalAuth()
const { roles } = useSessionRoles(() => false)
const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))
const search = ref('')
const debouncedSearch = ref('')
const entries = shallowRef<CourseEntry[]>([])
const serverFacets = shallowRef<ServerFacets>()
const readinessByRun = shallowRef<ReadonlyMap<string, CourseCardReadiness>>(new Map())
provide(readinessKey, readinessByRun)
const status = ref('all')
const offer = ref('all')
const lecturer = ref('all')
const company = ref('all')
const phase = ref('all')
const mine = ref(false)
const sort = ref<CourseSortKey>('date')
const baseComplete = ref(false)
const serverFilterActive = ref(false)

function uniqueIdByLabel<T extends { id: string }>(rows: readonly T[], label: (row: T) => string) {
  const counts = new Map<string, number>()
  const first = new Map<string, string>()
  for (const row of rows) {
    const key = label(row)
    counts.set(key, (counts.get(key) ?? 0) + 1)
    if (!first.has(key)) first.set(key, row.id)
  }
  const unique = new Map<string, string>()
  for (const [key, count] of counts) {
    const id = first.get(key)
    if (count === 1 && id) unique.set(key, id)
  }
  return unique
}

const lecturerIds = computed(() =>
  serverFacets.value
    ? uniqueIdByLabel(serverFacets.value.lecturers, (row) => row.display_name)
    : new Map<string, string>(),
)
const companyIds = computed(() =>
  serverFacets.value
    ? uniqueIdByLabel(serverFacets.value.companies, (row) => row.name)
    : new Map<string, string>(),
)
const selectedLecturerId = computed(() =>
  lecturer.value === 'all' ? null : (lecturerIds.value.get(lecturer.value) ?? null),
)
const selectedCompanyId = computed(() =>
  company.value === 'all' ? null : (companyIds.value.get(company.value) ?? null),
)
const normalizedTemplateFilter = computed(() => props.templateFilter?.trim().toLowerCase() ?? '')
const templateFilterLabel = computed(() => {
  const target = normalizedTemplateFilter.value
  if (!target) return ''
  const match = entries.value.find((entry) => entry.row.template_id?.toLowerCase() === target)
  return match ? `Vorlage: ${match.title}` : `Vorlage: ${target.slice(0, 8)}…`
})
const filtered = computed(() => {
  const targetTemplate = normalizedTemplateFilter.value
  const list = targetTemplate
    ? entries.value.filter((entry) => entry.row.template_id?.toLowerCase() === targetTemplate)
    : entries.value
  return sortCourses(
    filterCourses(list, search.value, status.value, offer.value, Date.now(), {
      lecturer: lecturer.value,
      company: company.value,
      phase: phase.value,
      mine: mine.value ? props.actor : undefined,
    }),
    sort.value,
  )
})
const facets = computed(() => {
  if (!serverFacets.value) return courseFacetOptions(entries.value)
  return {
    lecturers: [...new Set(serverFacets.value.lecturers.map((row) => row.display_name))].sort(
      deCollator.compare,
    ),
    companies: [...new Set(serverFacets.value.companies.map((row) => row.name))].sort(deCollator.compare),
  }
})
type CourseFilterPreset = {
  search: string
  status: string
  offer: string
  lecturer: string
  company: string
  phase: string
  mine: boolean
  sort: CourseSortKey
}
const filterPresetScope = 'courses-directory'
const filterPresets = shallowRef<FilterPreset<CourseFilterPreset>[]>([])

function loadPresetsForActor(actorId?: string) {
  filterPresets.value = actorId ? loadFilterPresets<CourseFilterPreset>(filterPresetScope, actorId) : []
}
function saveCurrentPreset(name: string) {
  if (!props.actor) return
  filterPresets.value = saveFilterPreset<CourseFilterPreset>(filterPresetScope, props.actor, name, {
    search: search.value,
    status: status.value,
    offer: offer.value,
    lecturer: lecturer.value,
    company: company.value,
    phase: phase.value,
    mine: mine.value,
    sort: sort.value,
  })
}
function applyFilterPreset(id: string) {
  const found = filterPresets.value.find((item) => item.id === id)
  if (!found) return
  const f = found.filters
  search.value = f.search
  status.value = f.status
  offer.value = f.offer
  lecturer.value = f.lecturer
  company.value = f.company
  phase.value = f.phase
  mine.value = f.mine
  sort.value = f.sort
}
function removeFilterPreset(id: string) {
  if (!props.actor) return
  filterPresets.value = deleteFilterPreset<CourseFilterPreset>(filterPresetScope, props.actor, id)
}

const loading = ref(false)
const more = ref(false)
const lastLoadAppend = ref(false)
const failure = ref<CourseFailure>()
let listRequest: AbortController | undefined
let facetsRequest: AbortController | undefined
let readinessRequest: AbortController | undefined
let searchTimer: ReturnType<typeof setTimeout> | undefined
let lastFilterKey = JSON.stringify([null, null, ''])

function currentFilterKey() {
  return JSON.stringify([selectedCompanyId.value, selectedLecturerId.value, debouncedSearch.value])
}

async function loadFacets(force = false) {
  facetsRequest?.abort()
  const currentSession = session.value
  if (!portal || !props.actor || !currentSession) {
    serverFacets.value = undefined
    return
  }
  const actor = props.actor
  const controller = new AbortController()
  facetsRequest = controller
  try {
    const parsed = await fetchPortalQuery(
      { userId: actor, key: 'course-facets', ttlMs: 45_000, force, signal: controller.signal },
      async (sharedSignal) => {
        const activeSession = session.value
        if (!activeSession) throw new Error('session_changed')
        const data = await sessionRequest(
          portal,
          activeSession,
          'course_library',
          { p_lookup: 'facets', internal: false, own: false },
          sharedSignal,
        )
        const result = serverFacetsSchema.safeParse(data)
        if (!result.success) throw new Error('invalid_facets')
        return result.data
      },
    )
    if (!controller.signal.aborted && facetsRequest === controller) serverFacets.value = parsed
  } catch {
    // Gracefully fall back to loaded-page facets if backend or mock does not stub facets.
  }
}

async function loadReadiness(pageRows: CourseSummary[], force = false) {
  if (!portal || !props.actor || !session.value) return
  const actor = props.actor
  const { bundled, clearedIds, missingIds } = extractBundledReadiness(pageRows)
  if (bundled.size > 0 || clearedIds.length > 0) {
    const next = new Map(readinessByRun.value)
    let changed = false
    for (const [id, item] of bundled) {
      next.set(id, item)
      changed = true
    }
    for (const id of clearedIds) {
      if (next.delete(id)) changed = true
    }
    if (changed) readinessByRun.value = next
  }
  const missing = missingIds.filter((id) => force || !readinessByRun.value.has(id))
  if (!missing.length) return
  readinessRequest ??= new AbortController()
  const controller = readinessRequest
  const { signal } = controller
  const chunks: string[][] = []
  for (let i = 0; i < missing.length; i += courseCardReadinessLimit) {
    chunks.push(missing.slice(i, i + courseCardReadinessLimit))
  }
  const batches = await Promise.all(
    chunks.map(async (chunk) => {
      try {
        const key = ['course-readiness-batch:', [...chunk].sort().join(',')] as const
        return await fetchPortalQuery(
          { userId: actor, key, ttlMs: 30_000, force, signal },
          async (sharedSignal) => {
            const activeSession = session.value
            if (!activeSession) throw new Error('session_changed')
            const data = await sessionRequest(
              portal,
              activeSession,
              'course_card_readiness',
              { p_course_run_ids: chunk },
              sharedSignal,
            )
            const parsed = courseCardReadinessListSchema.safeParse(data)
            if (!parsed.success) throw new Error('invalid_readiness')
            return parsed.data
          },
        )
      } catch {
        return []
      }
    }),
  )
  if (signal.aborted || readinessRequest !== controller) return
  const items = batches.flat()
  if (!items.length) return
  const next = new Map(readinessByRun.value)
  for (const item of items) next.set(item.id, item)
  readinessByRun.value = next
}

async function load(append = false, force = false) {
  listRequest?.abort()
  listRequest = new AbortController()
  const { signal } = listRequest
  lastLoadAppend.value = append
  failure.value = undefined
  const currentSession = session.value
  if (!portal || !props.actor || !currentSession) {
    entries.value = []
    more.value = false
    baseComplete.value = false
    serverFilterActive.value = false
    loading.value = false
    failure.value = 'denied'
    return
  }
  const actor = props.actor
  loading.value = true
  const cursor = append ? entries.value.at(-1)?.row : undefined
  const hasServerFilter = Boolean(
    selectedCompanyId.value || selectedLecturerId.value || debouncedSearch.value,
  )
  const args = {
    ...courseRequest(actor, cursor, true, true),
    company: selectedCompanyId.value,
    ...(selectedLecturerId.value ? { lecturer: selectedLecturerId.value } : {}),
    ...(debouncedSearch.value ? { search: debouncedSearch.value } : {}),
  }
  const cacheKey = [
    'course-list:',
    cursor?.created_at ?? '',
    cursor?.id ?? '',
    selectedCompanyId.value ?? '',
    selectedLecturerId.value ?? '',
    debouncedSearch.value,
  ] as const
  try {
    const data = await fetchPortalQuery(
      { userId: actor, key: cacheKey, ttlMs: 25_000, force, signal },
      async (sharedSignal) => {
        const activeSession = session.value
        if (!activeSession) throw new Error('session_changed')
        return sessionRequest(portal, activeSession, 'course_library', args, sharedSignal)
      },
    )
    if (signal.aborted) return
    const page = coursePage(data, cursor)
    const previous = new Set(append ? entries.value.map((entry) => entry.row.id) : [])
    if (page.some((row) => previous.has(row.id))) throw new Error('COURSE_DUPLICATE')
    const mapped = page.map(indexCourse)
    entries.value = append ? [...entries.value, ...mapped] : mapped
    more.value = page.length === coursePageSize
    if (!append) {
      if (!hasServerFilter) {
        serverFilterActive.value = false
        baseComplete.value = page.length < coursePageSize
      } else {
        serverFilterActive.value = true
        baseComplete.value = false
      }
    } else if (!serverFilterActive.value && page.length < coursePageSize) {
      baseComplete.value = true
    }
    lastFilterKey = currentFilterKey()
    void loadReadiness(page, force)
  } catch (error) {
    if (!signal.aborted) {
      failure.value = courseFailure(error)
      if (failure.value === 'denied') {
        entries.value = []
        baseComplete.value = false
        serverFilterActive.value = false
      }
    }
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(search, (term) => {
  if (searchTimer) clearTimeout(searchTimer)
  const normalized = term.trim()
  if (!normalized) {
    debouncedSearch.value = ''
    return
  }
  searchTimer = setTimeout(() => {
    debouncedSearch.value = normalized
  }, 250)
})

watch([selectedCompanyId, selectedLecturerId, debouncedSearch], () => {
  if (!props.actor) return
  if (currentFilterKey() === lastFilterKey) return
  if (baseComplete.value && !serverFilterActive.value) return
  void load(false)
})

watch(
  () => props.actor,
  () => {
    if (searchTimer) clearTimeout(searchTimer)
    readinessRequest?.abort()
    readinessRequest = undefined
    readinessByRun.value = new Map()
    serverFacets.value = undefined
    entries.value = []
    more.value = false
    baseComplete.value = false
    serverFilterActive.value = false
    search.value = ''
    debouncedSearch.value = ''
    status.value = 'all'
    offer.value = 'all'
    lecturer.value = company.value = phase.value = 'all'
    mine.value = false
    sort.value = 'date'
    lastFilterKey = JSON.stringify([null, null, ''])
    loadPresetsForActor(props.actor)
    void loadFacets()
    void load()
  },
  { immediate: true },
)
watch(
  () => props.refreshTick,
  () => {
    readinessRequest?.abort()
    readinessRequest = undefined
    baseComplete.value = false
    serverFilterActive.value = false
    if (props.actor) {
      for (const prefix of ['course-list:', 'course-facets', 'course-readiness-batch:'] as const) {
        const queryKey = portalQueryKey(props.actor, '', prefix)
        portalQueryClient.removeQueries({ queryKey, type: 'inactive' })
        void portalQueryClient.invalidateQueries({ queryKey, refetchType: 'active' })
      }
    } else {
      invalidateDomainQueries('course-list:', 'course-facets', 'course-readiness-batch:')
    }
    void loadFacets(true)
    void load(false, true)
  },
)
onScopeDispose(() => {
  if (searchTimer) clearTimeout(searchTimer)
  listRequest?.abort()
  facetsRequest?.abort()
  readinessRequest?.abort()
})

const rows = computed<CourseSummary[]>(() => entries.value.map((entry) => entry.row))

// --- Multi-select bulk actions ---
type BulkDeleteItem = {
  id: string
  title: string
  plan: DeletionPlan | null
  status: 'pending' | 'deleted' | 'blocked' | 'denied' | 'failed'
}
const selectionMode = ref(false)
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const lastSelectedId = ref('')
const bulkBusy = ref(false)
const bulkNotice = shallowRef<{ tone: 'success' | 'warning' | 'destructive'; message: string }>()
const bulkArchiveDialog = ref<'archive' | 'restore' | undefined>()
const bulkDeleteOpen = ref(false)
const bulkDeleteLoading = ref(false)
const bulkDeleteError = ref('')
const bulkDeleteItems = shallowRef<BulkDeleteItem[]>([])
const bulkDeleteAck = ref(false)
const bulkDeleteConfirmText = ref('')
let bulkAbort: AbortController | undefined
onScopeDispose(() => bulkAbort?.abort())

const selectedRows = computed(() => rows.value.filter((row) => selectedIds.value.has(row.id)))
const selectedActiveRows = computed(() => selectedRows.value.filter((row) => !row.archived_at))
const selectedArchivedRows = computed(() => selectedRows.value.filter((row) => !!row.archived_at))
const selectedPublishableRows = computed(() =>
  selectedActiveRows.value.filter(
    (row) => !row.published && Boolean(row.template_id) && row.jobs.length === 0,
  ),
)
const selectedUnpublishableRows = computed(() =>
  selectedActiveRows.value.filter(
    (row) => row.published && Boolean(row.template_id) && row.jobs.length === 0,
  ),
)
const dependencyNames: Record<string, string> = {
  'public.course_runs': 'Kurse',
  'public.course_sessions': 'Termine',
  'private.course_sessions': 'Termine',
  'public.jobs': 'Aufträge',
  'public.job_sessions': 'Auftragstermine',
  'public.job_claims': 'Auftragszusagen',
  'public.assignment_sessions': 'Zuweisungstermine',
  'public.claim_events': 'Zuweisungsverlauf',
  'public.chat_rooms': 'Chaträume',
  'public.chat_members': 'Chatmitglieder',
  'public.messages': 'Nachrichten',
  'public.documents': 'Dokumente',
  'public.document_versions': 'Dokumentversionen',
  'public.invoices': 'Rechnungen',
  'public.invoice_items': 'Rechnungspositionen',
  'public.payment_records': 'Zahlungen',
  'public.course_enrolments': 'Einschreibungen',
  'public.notifications': 'Benachrichtigungen',
  'public.support_tickets': 'Supportanfragen',
  'public.website_enquiries': 'Webseitenanfragen',
  'private.course_resources': 'Kursmaterialien',
  'private.course_resource_acknowledgements': 'Materialbestätigungen',
  'private.course_attendance': 'Anwesenheitslisten',
  'private.course_teaching_outlines': 'Unterrichtsplanungen',
  'private.course_access_preparation': 'Zugangsvorbereitungen',
  'private.course_material_metadata_revisions': 'Materialversionen',
  'private.course_run_job_requests': 'Auftragsanfragen',
  'private.claim_revenue_ledger': 'Honorar- und Umsatzbuchungen',
  'private.company_lecturer_decisions': 'Dozentenentscheidungen',
  'private.job_dispatch': 'Dispositionsdaten',
  'private.course_weighted_policies': 'Bewertungsschemata',
  'private.wiki_revision_course_templates': 'Wiki-Verknüpfungen',
}
function humanizeDependency(table: string): string {
  if (dependencyNames[table]) return dependencyNames[table]!
  const bare = table.includes('.') ? table.slice(table.indexOf('.') + 1) : table
  return bare.replace(/_/g, ' ')
}
const minArchiveCount = computed(() => (isAdmin.value ? 1 : 2))
const canBulkArchive = computed(
  () => selectedActiveRows.value.length >= minArchiveCount.value && selectedActiveRows.value.length <= 50,
)
const canBulkRestore = computed(
  () => selectedArchivedRows.value.length >= minArchiveCount.value && selectedArchivedRows.value.length <= 50,
)
const confirmableDeleteItems = computed(() =>
  bulkDeleteItems.value.filter(
    (item) => item.status === 'pending' && item.plan?.can_confirm && item.plan.blockers.length === 0,
  ),
)
const canConfirmBulkDelete = computed(
  () =>
    !bulkDeleteLoading.value &&
    !bulkBusy.value &&
    confirmableDeleteItems.value.length > 0 &&
    bulkDeleteAck.value &&
    bulkDeleteConfirmText.value.trim() === 'DELETE',
)

watch(selectionMode, (enabled) => {
  if (!enabled) clearSelection()
})
watch([() => props.actor, () => props.refreshTick], () => {
  selectedIds.value = new Set()
  lastSelectedId.value = ''
  bulkArchiveDialog.value = undefined
})

function toggleSelect(id: string, shiftKey = false) {
  const next = new Set(selectedIds.value)
  const shouldSelect = !next.has(id)
  if (shiftKey && lastSelectedId.value && lastSelectedId.value !== id) {
    const ordered = filtered.value.map((entry) => entry.row.id)
    const startIdx = ordered.indexOf(lastSelectedId.value)
    const endIdx = ordered.indexOf(id)
    if (startIdx >= 0 && endIdx >= 0) {
      const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
      for (let i = from; i <= to; i++) {
        const rangeId = ordered[i]
        if (!rangeId) continue
        if (shouldSelect) next.add(rangeId)
        else next.delete(rangeId)
      }
      selectedIds.value = next
      lastSelectedId.value = id
      return
    }
  }
  if (shouldSelect) next.add(id)
  else next.delete(id)
  selectedIds.value = next
  lastSelectedId.value = id
}
function selectAllVisible() {
  selectedIds.value = new Set(filtered.value.map((entry) => entry.row.id))
}
function clearSelection() {
  selectedIds.value = new Set()
  lastSelectedId.value = ''
  bulkArchiveDialog.value = undefined
}
function openBulkArchive(mode: 'archive' | 'restore') {
  if (bulkBusy.value) return
  if (mode === 'archive' && !canBulkArchive.value) return
  if (mode === 'restore' && !canBulkRestore.value) return
  bulkNotice.value = undefined
  bulkArchiveDialog.value = mode
}
async function executeBulkArchive() {
  const mode = bulkArchiveDialog.value
  if (!mode || !portal || !session.value || bulkBusy.value) return
  const archive = mode === 'archive'
  const sourceRows = archive ? selectedActiveRows.value : selectedArchivedRows.value
  const items = archiveRows(sourceRows, !archive, 0)
  const useOverride = items.length === 1 && isAdmin.value
  if (!useOverride && items.length < 2) {
    bulkArchiveDialog.value = undefined
    return
  }
  bulkAbort?.abort()
  const controller = new AbortController()
  bulkAbort = controller
  bulkBusy.value = true
  bulkNotice.value = undefined
  try {
    const ctx = { client: portal, session: session.value, signal: controller.signal }
    if (useOverride) {
      const payload = {
        p_archive: archive,
        p_items: items.map(({ id, published, archived_at, organisation_id }) => ({
          id,
          published,
          archived_at,
          organisation_id,
        })),
        p_admin_override: true,
      }
      const receipt = z
        .int()
        .min(1)
        .max(50)
        .parse(await courseRpc(ctx, 'archive_course_runs', payload))
      if (receipt !== items.length) throw new Error('archive_receipt')
    } else {
      await applyArchive(ctx, items, archive)
    }
    if (controller.signal.aborted) return
    invalidateDomainQueries(
      'course-list:',
      'course-facets',
      'course-readiness-batch:',
      ...items.map((item) => `course-detail:${item.id}`),
      'agenda',
      'orders:',
      'dashboard',
    )
    bulkArchiveDialog.value = undefined
    selectedIds.value = new Set()
    lastSelectedId.value = ''
    bulkNotice.value = {
      tone: 'success',
      message: archive
        ? `${items.length} ${items.length === 1 ? 'Kurs' : 'Kurse'} archiviert.`
        : `${items.length} ${items.length === 1 ? 'Kurs' : 'Kurse'} wiederhergestellt.`,
    }
    emit('refresh')
  } catch {
    if (!controller.signal.aborted) {
      bulkArchiveDialog.value = undefined
      bulkNotice.value = {
        tone: 'destructive',
        message: archive
          ? 'Archivierung fehlgeschlagen. Offene Aufträge oder geänderter Status können die Archivierung verhindern.'
          : 'Wiederherstellung fehlgeschlagen. Bitte aktualisiere die Übersicht.',
      }
    }
  } finally {
    if (bulkAbort === controller) {
      bulkAbort = undefined
      bulkBusy.value = false
    }
  }
}
async function openBulkDeletePreview() {
  if (!portal || !session.value || bulkBusy.value) return
  const targetRows = selectedRows.value.slice(0, 10)
  if (!targetRows.length) return
  bulkAbort?.abort()
  const controller = new AbortController()
  bulkAbort = controller
  bulkDeleteOpen.value = true
  bulkDeleteLoading.value = true
  bulkDeleteError.value = ''
  bulkDeleteAck.value = false
  bulkDeleteConfirmText.value = ''
  bulkDeleteItems.value = []
  try {
    const raw = await sessionRequest(
      portal,
      session.value,
      'preview_course_deletions',
      { p_ids: targetRows.map((row) => row.id) },
      controller.signal,
    )
    if (controller.signal.aborted) return
    const plans = batchDeletionResponseSchema.parse(raw)
    bulkDeleteItems.value = targetRows.map((row, index) => {
      const plan = plans[index] ?? null
      const title = row.course_template_summary?.title?.trim() || row.jobs[0]?.title || 'Kurs'
      if (!plan) return { id: row.id, title, plan: null, status: 'denied' }
      if (!plan.can_confirm || plan.blockers.length > 0) {
        return { id: row.id, title: plan.label || title, plan, status: 'blocked' }
      }
      return { id: row.id, title: plan.label || title, plan, status: 'pending' }
    })
  } catch (error) {
    if (!controller.signal.aborted) {
      bulkDeleteError.value =
        deletionFailure(error) === 'denied'
          ? 'Keine Berechtigung für die Löschvorschau.'
          : 'Die Löschvorschau konnte nicht geladen werden.'
    }
  } finally {
    if (bulkAbort === controller) {
      bulkAbort = undefined
      bulkDeleteLoading.value = false
    }
  }
}
async function saveCourseRunWithEditor(id: string, payload: Record<string, unknown>, signal: AbortSignal) {
  if (!portal || !session.value) throw new Error('session_changed')
  signal.throwIfAborted()
  let activeSession = (await resolveCurrentSession(portal, session.value)).session
  signal.throwIfAborted()
  let tokenRetried = false
  let busyAttempt = 0
  const args = { p_id: id, p_payload: payload }
  for (;;) {
    const { error, status } = await portal
      .rpc('save_course_run', args)
      .setHeader('Authorization', 'Bearer ' + activeSession.access_token)
      .setHeader('X-Luminovia-Editor', 'course-v1')
      .abortSignal(AbortSignal.any([signal, AbortSignal.timeout(RPC_TIMEOUT_MS)]))
    signal.throwIfAborted()
    if (!error) {
      await resolveCurrentSession(portal, activeSession)
      signal.throwIfAborted()
      return
    }
    if (!tokenRetried && isAuthTokenError(error, status)) {
      const resolved = await resolveCurrentSession(portal, activeSession)
      signal.throwIfAborted()
      if (resolved.rotated) {
        activeSession = resolved.session
        tokenRetried = true
        continue
      }
    }
    const delay = BUSY_RETRY_DELAYS_MS[busyAttempt++]
    if (delay === undefined || !shouldRetryBusyRpc(error, status, args)) throw error
    await sleepAbortable(delay, signal)
    activeSession = (await resolveCurrentSession(portal, activeSession)).session
    signal.throwIfAborted()
  }
}
async function publishCourseRuns(targets: readonly CourseSummary[], publish: boolean) {
  if (!portal || !session.value || bulkBusy.value || !targets.length) return
  bulkAbort?.abort()
  const controller = new AbortController()
  bulkAbort = controller
  bulkBusy.value = true
  bulkNotice.value = undefined
  let updated = 0
  let skipped = 0
  let failed = 0
  const updatedIds: string[] = []
  try {
    for (const row of targets) {
      if (controller.signal.aborted) return
      if (row.archived_at || !row.template_id || row.jobs.length > 0) {
        skipped++
        continue
      }
      try {
        const payload = {
          template_id: row.template_id,
          organisation_id: row.organisation_id ?? null,
          delivery_type: row.delivery_type ?? 'online',
          venue: row.venue ?? '',
          time_zone: row.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone,
          teaching_language: row.teaching_language ?? '',
          published: publish,
          archived: Boolean(row.archived_at),
          sessions: row.course_sessions.map((s) => ({ starts_at: s.starts_at, ends_at: s.ends_at })),
          ...(isAdmin.value ? { p_admin_override: true } : {}),
        }
        await saveCourseRunWithEditor(row.id, payload, controller.signal)
        updated++
        updatedIds.push(row.id)
      } catch {
        failed++
      }
    }
    if (controller.signal.aborted) return
    const actionLabel = publish ? 'veröffentlicht' : 'auf Entwurf gesetzt'
    const parts = [`${updated} ${updated === 1 ? 'Kurs' : 'Kurse'} ${actionLabel}`]
    if (skipped > 0)
      parts.push(`${skipped} übersprungen (verknüpfte Aufträge, fehlende Vorlage oder archiviert)`)
    if (failed > 0) parts.push(`${failed} fehlgeschlagen`)
    bulkNotice.value = {
      tone: failed > 0 ? 'warning' : skipped > 0 && updated === 0 ? 'warning' : 'success',
      message: parts.join(' · ') + '.',
    }
    if (updated > 0) {
      invalidateDomainQueries(
        'course-list:',
        'course-facets',
        'course-readiness-batch:',
        ...updatedIds.map((id) => `course-detail:${id}`),
        'agenda',
        'orders:',
        'dashboard',
      )
      selectedIds.value = new Set()
      emit('refresh')
    }
  } finally {
    if (bulkAbort === controller) {
      bulkAbort = undefined
      bulkBusy.value = false
    }
  }
}

async function duplicateCourseRuns(targets: readonly CourseSummary[]) {
  if (!portal || !session.value || bulkBusy.value || !targets.length) return
  bulkAbort?.abort()
  const controller = new AbortController()
  bulkAbort = controller
  bulkBusy.value = true
  bulkNotice.value = undefined
  let duplicated = 0
  let failed = 0
  try {
    for (const row of targets) {
      if (controller.signal.aborted) return
      try {
        const raw = await sessionRequest(
          portal,
          session.value,
          'duplicate_course_run',
          { p_id: row.id },
          controller.signal,
        )
        z.uuid().parse(raw)
        duplicated++
      } catch {
        failed++
      }
    }
    if (controller.signal.aborted) return
    bulkNotice.value = {
      tone: failed === 0 ? 'success' : 'warning',
      message:
        failed === 0
          ? `${duplicated} ${duplicated === 1 ? 'Durchführung' : 'Durchführungen'} als Entwurf dupliziert.`
          : `${duplicated} dupliziert, ${failed} fehlgeschlagen.`,
    }
    if (duplicated > 0) {
      invalidateDomainQueries(
        'course-list:',
        'course-facets',
        'course-readiness-batch:',
        'agenda',
        'orders:',
        'dashboard',
      )
      selectedIds.value = new Set()
      emit('refresh')
    }
  } finally {
    if (bulkAbort === controller) {
      bulkAbort = undefined
      bulkBusy.value = false
    }
  }
}

function onQuickDuplicate(id: string) {
  const row = rows.value.find((item) => item.id === id)
  if (row) void duplicateCourseRuns([row])
}
function onQuickPublish(id: string, publish: boolean) {
  const row = rows.value.find((item) => item.id === id)
  if (row) void publishCourseRuns([row], publish)
}
function onQuickArchive(id: string, archive: boolean) {
  const row = rows.value.find((item) => item.id === id)
  if (!row) return
  if (!isAdmin.value) {
    bulkNotice.value = {
      tone: 'warning',
      message:
        'Einzelarchivierung erfordert Admin-Rechte. Wähle mindestens 2 Kurse für die Sammelarchivierung aus.',
    }
    return
  }
  selectedIds.value = new Set([row.id])
  openBulkArchive(archive ? 'archive' : 'restore')
}

async function exportBulkJson(targets: readonly CourseSummary[]) {
  if (!portal || !session.value || bulkBusy.value || !targets.length) return
  bulkAbort?.abort()
  const controller = new AbortController()
  bulkAbort = controller
  bulkBusy.value = true
  bulkNotice.value = undefined
  const exchangeCtx = {
    client: portal,
    session: session.value,
    permissions: permissions.value,
    signal: controller.signal,
    config,
  }
  try {
    if (targets.length === 1 && targets[0]) {
      const { output, filename } = await portableExport(exchangeCtx, {
        kind: 'run',
        id: targets[0].id,
        materials: false,
        budget: false,
        assignee: false,
      })
      if (controller.signal.aborted) return
      saveJson(output, filename)
      bulkNotice.value = { tone: 'success', message: 'Kurs als JSON exportiert.' }
      return
    }
    const items: unknown[] = []
    let failed = 0
    for (const row of targets) {
      if (controller.signal.aborted) return
      try {
        const { output } = await portableExport(exchangeCtx, {
          kind: 'run',
          id: row.id,
          materials: false,
          budget: false,
          assignee: false,
        })
        items.push(output)
      } catch {
        failed++
      }
    }
    if (controller.signal.aborted) return
    if (!items.length) {
      bulkNotice.value = { tone: 'destructive', message: 'JSON-Export fehlgeschlagen.' }
      return
    }
    saveJson(
      { format: 'luminovia-course-runs-bundle-v1', exported_at: new Date().toISOString(), items },
      'luminovia-kurse-auswahl.json',
    )
    bulkNotice.value = {
      tone: failed ? 'warning' : 'success',
      message: failed
        ? `${items.length} Kurse als JSON exportiert, ${failed} fehlgeschlagen.`
        : `${items.length} Kurse als JSON exportiert.`,
    }
  } catch {
    if (!controller.signal.aborted) {
      bulkNotice.value = {
        tone: 'destructive',
        message: 'JSON-Export fehlgeschlagen (ggf. Paketgröße überschritten).',
      }
    }
  } finally {
    if (bulkAbort === controller) {
      bulkAbort = undefined
      bulkBusy.value = false
    }
  }
}

async function executeBulkDelete() {
  if (!portal || !session.value || !canConfirmBulkDelete.value) return
  bulkAbort?.abort()
  const controller = new AbortController()
  bulkAbort = controller
  bulkBusy.value = true
  bulkDeleteError.value = ''
  const nextItems = bulkDeleteItems.value.map((item) => ({ ...item }))
  let deletedCount = 0
  let failedCount = 0
  const deletedIds: string[] = []
  try {
    for (const item of nextItems) {
      if (controller.signal.aborted) return
      if (item.status !== 'pending' || !item.plan || !item.plan.can_confirm || item.plan.blockers.length) {
        continue
      }
      try {
        const attempt = buildDeletionAttempt(
          item.plan,
          item.id,
          bulkDeleteAck.value,
          bulkDeleteConfirmText.value,
        )
        const receipt = await confirmEntityDeletion(
          { client: portal, session: session.value, signal: controller.signal },
          'course_run',
          attempt,
        )
        if (receipt.status === 'completed') {
          item.status = 'deleted'
          deletedCount++
          deletedIds.push(item.id)
        } else {
          item.status = 'failed'
          failedCount++
        }
      } catch {
        item.status = 'failed'
        failedCount++
      }
    }
    if (controller.signal.aborted) return
    bulkDeleteItems.value = nextItems
    if (failedCount === 0) {
      bulkDeleteOpen.value = false
      selectedIds.value = new Set()
      bulkNotice.value = {
        tone: 'success',
        message: `${deletedCount} ${deletedCount === 1 ? 'Durchführung' : 'Durchführungen'} endgültig gelöscht.`,
      }
    } else {
      bulkDeleteError.value = `${deletedCount} gelöscht, ${failedCount} fehlgeschlagen oder ausstehend. Der Dialog bleibt zur Prüfung geöffnet.`
    }
    if (deletedCount > 0) {
      invalidateDomainQueries(
        'course-list:',
        'course-facets',
        'course-readiness-batch:',
        ...deletedIds.map((id) => `course-detail:${id}`),
        'agenda',
        'orders:',
        'dashboard',
      )
      emit('refresh')
    }
  } finally {
    if (bulkAbort === controller) {
      bulkAbort = undefined
      bulkBusy.value = false
    }
  }
}
</script>

<template>
  <CourseDirectoryCard
    v-model:search="search"
    v-model:status="status"
    v-model:offer="offer"
    v-model:lecturer="lecturer"
    v-model:company="company"
    v-model:phase="phase"
    v-model:mine="mine"
    v-model:sort="sort"
    :lecturers="facets.lecturers"
    :companies="facets.companies"
    :can-filter-mine="!!actor"
    :total="entries.length"
    :filtered="filtered"
    :selected="selected"
    :loading="loading"
    :more="more"
    :failure="failure"
    :can-plan="canPlan"
    :show-actions="showActions"
    :template-filter="normalizedTemplateFilter"
    :template-filter-label="templateFilterLabel"
    :selection-mode="selectionMode"
    :selected-ids="selectedIds"
    :bulk-busy="bulkBusy"
    :bulk-notice="bulkNotice"
    :can-bulk-archive="canBulkArchive"
    :can-bulk-restore="canBulkRestore"
    :selected-active-count="selectedActiveRows.length"
    :selected-archived-count="selectedArchivedRows.length"
    :selected-publishable-count="selectedPublishableRows.length"
    :selected-unpublishable-count="selectedUnpublishableRows.length"
    :presets="filterPresets"
    @refresh="emit('refresh')"
    @select="emit('select', $event)"
    @clear-template="emit('clearTemplate')"
    @toggle-selection-mode="selectionMode = !selectionMode"
    @toggle-select="toggleSelect"
    @select-all-visible="selectAllVisible"
    @clear-selection="clearSelection"
    @request-bulk-archive="openBulkArchive"
    @request-bulk-publish="
      (publish) => publishCourseRuns(publish ? selectedPublishableRows : selectedUnpublishableRows, publish)
    "
    @request-bulk-duplicate="duplicateCourseRuns(selectedRows)"
    @request-bulk-json-export="exportBulkJson(selectedRows)"
    @request-bulk-delete-preview="openBulkDeletePreview"
    @quick-duplicate="onQuickDuplicate"
    @quick-publish="onQuickPublish"
    @quick-archive="onQuickArchive"
    @quick-edit="emit('quickEdit', $event)"
    @quick-delete="emit('quickDelete', $event)"
    @save-preset="saveCurrentPreset"
    @apply-preset="applyFilterPreset"
    @delete-preset="removeFilterPreset"
    @retry="load(lastLoadAppend)"
    @load-more="load(true)"
  >
    <template #removal>
      <slot name="removal" />
    </template>
    <template #actions>
      <slot name="actions" :rows="rows" />
    </template>
    <template #export>
      <slot name="export" :rows="rows" />
    </template>
  </CourseDirectoryCard>

  <Dialog
    :open="!!bulkArchiveDialog"
    :title="bulkArchiveDialog === 'archive' ? 'Kurse archivieren' : 'Kurse wiederherstellen'"
    :description="
      bulkArchiveDialog === 'archive'
        ? `${selectedActiveRows.length} aktive Durchführungen werden archiviert.`
        : `${selectedArchivedRows.length} archivierte Durchführungen werden wiederhergestellt.`
    "
    @update:open="!$event && !bulkBusy && (bulkArchiveDialog = undefined)"
  >
    <div v-if="bulkArchiveDialog" class="grid gap-3 text-sm">
      <Alert tone="warning">
        {{
          bulkArchiveDialog === 'archive'
            ? 'Offene oder besetzte Aufträge können die Archivierung verhindern. Der Veröffentlichungsstatus bleibt erhalten.'
            : 'Veröffentlichte Kurse werden wieder sichtbar.'
        }}
      </Alert>
      <ul
        class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
      >
        <li
          v-for="row in (bulkArchiveDialog === 'archive' ? selectedActiveRows : selectedArchivedRows).slice(
            0,
            10,
          )"
          :key="row.id"
          class="truncate"
        >
          {{ row.course_template_summary?.title || row.jobs[0]?.title || 'Kurs' }}
        </li>
      </ul>
    </div>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="bulkBusy" @click="bulkArchiveDialog = undefined"
          >Abbrechen</Button
        >
        <Button :disabled="bulkBusy" @click="executeBulkArchive">
          {{ bulkArchiveDialog === 'archive' ? 'Archivieren bestätigen' : 'Wiederherstellen bestätigen' }}
        </Button>
      </div>
    </template>
  </Dialog>

  <Dialog
    :open="bulkDeleteOpen"
    class="max-h-[90dvh] w-[min(46rem,calc(100%-2rem))]"
    title="Löschvorschau (Sammelauswahl)"
    description="Maximal 10 Durchführungen werden gleichzeitig geprüft. Nur ungebundene Einträge können gelöscht werden."
    @update:open="!$event && !bulkBusy && (bulkDeleteOpen = false)"
  >
    <div class="grid min-w-0 gap-4 text-sm">
      <AsyncState v-if="bulkDeleteLoading" state="loading" variant="rows" :count="3" />
      <Alert v-else-if="bulkDeleteError && !bulkDeleteItems.length" tone="destructive">{{
        bulkDeleteError
      }}</Alert>
      <template v-else>
        <Alert v-if="bulkDeleteError" tone="warning">{{ bulkDeleteError }}</Alert>
        <Alert v-if="selectedRows.length > 10" tone="info">
          Es werden nur die ersten 10 von {{ selectedRows.length }} ausgewählten Durchführungen geprüft.
        </Alert>
        <ul class="grid max-h-60 gap-2 overflow-y-auto">
          <li
            v-for="item in bulkDeleteItems"
            :key="item.id"
            class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/40 p-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="min-w-0 font-medium wrap-anywhere">{{ item.title }}</span>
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
            </div>
            <p v-if="item.plan && Object.keys(item.plan.counts).length" class="text-xs text-muted-foreground">
              Betroffene Einträge:
              {{
                Object.entries(item.plan.counts)
                  .map(([table, count]) => `${humanizeDependency(table)}: ${countFormatter.format(count)}`)
                  .join(' · ')
              }}
            </p>
            <p v-if="item.plan?.blockers.length" class="text-xs text-danger">
              Blocker:
              {{
                item.plan.blockers
                  .map((b) => `${humanizeDependency(b.kind)} (${countFormatter.format(b.count)})`)
                  .join(', ')
              }}
            </p>
          </li>
        </ul>
        <div v-if="confirmableDeleteItems.length" class="grid gap-3">
          <Alert tone="destructive">
            {{ confirmableDeleteItems.length }}
            {{ confirmableDeleteItems.length === 1 ? 'Durchführung wird' : 'Durchführungen werden' }}
            unwiderruflich gelöscht.
          </Alert>
          <Checkbox v-model="bulkDeleteAck" :disabled="bulkBusy">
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
              :disabled="bulkBusy"
            />
          </label>
        </div>
        <Alert v-else tone="info">Keine der ausgewählten Durchführungen ist derzeit löschbar.</Alert>
      </template>
    </div>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="bulkBusy" @click="bulkDeleteOpen = false">Schließen</Button>
        <Button
          v-if="confirmableDeleteItems.length"
          variant="destructive"
          :disabled="!canConfirmBulkDelete"
          @click="executeBulkDelete"
        >
          {{ confirmableDeleteItems.length }} endgültig löschen
        </Button>
      </div>
    </template>
  </Dialog>
</template>
