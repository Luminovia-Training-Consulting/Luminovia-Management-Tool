import {
  computed,
  onScopeDispose,
  ref,
  shallowRef,
  watch,
  type ComputedRef,
  type Ref,
  type ShallowRef,
} from 'vue'
import type { ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import { coursePage, courseRequest, courseTime, courseTitle, type CourseSummary } from '~/lib/course-library'
import { checkLabels, progressLabels, type ReadinessOverviewItem } from '~/lib/course-readiness'
import { downloadCsv } from '~/lib/csv-export'
import { sessionRequest } from '~/lib/order-request'
import { fetchPortalQuery } from '~/lib/query-client'
import {
  deleteFilterPreset,
  loadFilterPresets,
  saveFilterPreset,
  type FilterPreset,
} from '~/lib/saved-presets'
import type { RequestContext } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem } from '~/lib/select-items'

export type ReadinessStatusFilter = 'all' | 'ready' | 'attention_required' | 'blocked' | 'completed'
export type ReadinessSortBy = 'deadline' | 'date' | 'percentage' | 'title'

export interface ReadinessFilterPreset {
  search: string
  status: ReadinessStatusFilter
  company: string
  responsible: string
  check: string
  own: boolean
  past: boolean
  sort: ReadinessSortBy
}

export interface ReadinessListDeps {
  portal: RequestContext['client'] | null | undefined
  session: Ref<RequestContext['session'] | null | undefined>
  past: Ref<boolean>
  value: ShallowRef<ReadinessOverviewItem[] | undefined> | Ref<ReadinessOverviewItem[] | undefined>
  needsFallback: ComputedRef<boolean>
  roles: Ref<readonly string[]> | ComputedRef<readonly string[]>
}

export const readinessResponsibilities: Record<string, string> = {
  management: 'Verwaltung',
  company: 'Unternehmen',
  lecturer: 'Dozent:in',
  assignee: 'Zuständige Person',
}

export function readinessStatusColor(state: string) {
  if (state === 'ready' || state === 'completed') return 'success'
  if (state === 'blocked') return 'error'
  return 'warning'
}

export function readinessRingStroke(state: string) {
  if (state === 'ready' || state === 'completed') return 'stroke-success'
  if (state === 'blocked') return 'stroke-danger'
  return 'stroke-calendar-yellow'
}

export function readinessIsOverdue(row: ReadinessOverviewItem) {
  return Boolean(
    row.preparation_deadline &&
    row.status !== 'ready' &&
    row.status !== 'completed' &&
    Date.parse(row.preparation_deadline) < Date.parse(row.as_of),
  )
}

export function readinessOpenChecks(row: ReadinessOverviewItem) {
  return row.checks.filter((check) => check.applicable && !check.complete)
}

const PRESET_SCOPE = 'readiness-list'

export function useReadinessList(deps: ReadinessListDeps) {
  const { portal, session, past, value, needsFallback, roles } = deps

  const actorId = computed(() => session.value?.user.id ?? '')
  const own = ref(false)
  const search = ref('')
  const statusFilter = ref<ReadinessStatusFilter>('all')
  const companyFilter = ref('all')
  const responsibleFilter = ref('all')
  const checkFilter = ref('all')
  const sortBy = ref<ReadinessSortBy>('deadline')
  const filterOpen = ref(false)
  const selectionMode = ref(false)
  const selectedIds = shallowRef<string[]>([])
  const lastSelectedId = ref('')
  let nextShiftKey = false

  const filterPresets = shallowRef<FilterPreset<ReadinessFilterPreset>[]>([])
  const presetName = ref('')

  watch(
    actorId,
    (id) => {
      filterPresets.value = id ? loadFilterPresets<ReadinessFilterPreset>(PRESET_SCOPE, id) : []
    },
    { immediate: true },
  )

  function saveCurrentPreset() {
    const trimmed = presetName.value.trim()
    if (!trimmed || !actorId.value) return
    filterPresets.value = saveFilterPreset<ReadinessFilterPreset>(PRESET_SCOPE, actorId.value, trimmed, {
      search: search.value,
      status: statusFilter.value,
      company: companyFilter.value,
      responsible: responsibleFilter.value,
      check: checkFilter.value,
      own: own.value,
      past: past.value,
      sort: sortBy.value,
    })
    presetName.value = ''
  }

  function applyPreset(preset: FilterPreset<ReadinessFilterPreset>) {
    const f = preset.filters
    search.value = f.search
    statusFilter.value = f.status
    companyFilter.value = f.company
    responsibleFilter.value = f.responsible
    checkFilter.value = f.check
    own.value = f.own
    past.value = f.past
    sortBy.value = f.sort
    filterOpen.value = false
  }

  function removePreset(id: string) {
    if (!actorId.value) return
    filterPresets.value = deleteFilterPreset<ReadinessFilterPreset>(PRESET_SCOPE, actorId.value, id)
  }

  const popoverFilterCount = computed(() => {
    let count = 0
    if (companyFilter.value !== 'all') count++
    if (responsibleFilter.value !== 'all') count++
    if (checkFilter.value !== 'all') count++
    if (own.value) count++
    if (past.value) count++
    if (sortBy.value !== 'deadline') count++
    return count
  })

  const isClient = computed(() => roles.value.includes('client'))
  const fallbackRuns = shallowRef<CourseSummary[]>([])
  const fallbackLoading = ref(false)
  let fallbackController: AbortController | undefined

  watch(
    [needsFallback, isClient, () => session.value?.user.id],
    async ([empty, client, userId]) => {
      fallbackController?.abort()
      fallbackController = undefined
      fallbackRuns.value = []
      fallbackLoading.value = false
      const activeSession = session.value
      if (!empty || !client || !userId || !portal || !activeSession || activeSession.user.id !== userId) {
        return
      }
      const controller = new AbortController()
      fallbackController = controller
      fallbackLoading.value = true
      try {
        const data = await fetchPortalQuery(
          {
            userId,
            key: `readiness:fallback-runs:${userId}`,
            ttlMs: 30_000,
            signal: controller.signal,
          },
          (sharedSignal) => {
            const latest = session.value
            if (!latest || latest.user.id !== userId) {
              return Promise.reject(new Error('denied'))
            }
            return sessionRequest(
              portal,
              latest,
              'course_library',
              courseRequest(userId, undefined, false),
              sharedSignal,
            )
          },
        )
        if (controller.signal.aborted) return
        fallbackRuns.value = coursePage(data)
      } catch {
        // Leave fallback list empty; normal empty state stays visible.
      } finally {
        if (!controller.signal.aborted) fallbackLoading.value = false
      }
    },
    { immediate: true },
  )
  onScopeDispose(() => fallbackController?.abort())

  const kpis = computed(() => {
    const list = value.value ?? []
    let ready = 0
    let attention = 0
    let blocked = 0
    let completed = 0
    for (const item of list) {
      if (item.status === 'ready') ready++
      else if (item.status === 'attention_required') attention++
      else if (item.status === 'blocked') blocked++
      else if (item.status === 'completed') completed++
    }
    return { total: list.length, ready, attention, blocked, completed }
  })

  const companies = computed(() => {
    const names = new Set<string>()
    for (const item of value.value ?? []) {
      if (item.organisation_name) names.add(item.organisation_name)
    }
    return [...names].sort((a, b) => a.localeCompare(b, 'de'))
  })

  const responsibleOptions = computed(() => {
    const found = new Set<string>()
    for (const item of value.value ?? []) {
      for (const check of readinessOpenChecks(item)) found.add(check.responsible)
    }
    return [...found]
  })

  const checkOptions = computed(() => {
    const found = new Set<string>()
    for (const item of value.value ?? []) {
      for (const check of readinessOpenChecks(item)) found.add(check.code)
    }
    return [...found]
  })

  const rows = computed(() => {
    const list = value.value
    if (!list) return undefined
    const needle = search.value.trim().toLowerCase()
    const filtered = list.filter((item) => {
      if (own.value && !item.is_mine) return false
      if (statusFilter.value !== 'all' && item.status !== statusFilter.value) return false
      if (companyFilter.value !== 'all' && item.organisation_name !== companyFilter.value) return false
      const pending = readinessOpenChecks(item)
      if (
        responsibleFilter.value !== 'all' &&
        !pending.some((check) => check.responsible === responsibleFilter.value)
      ) {
        return false
      }
      if (checkFilter.value !== 'all' && !pending.some((check) => check.code === checkFilter.value)) {
        return false
      }
      return !needle || [item.title, item.organisation_name].join(' ').toLowerCase().includes(needle)
    })
    return [...filtered].sort((a, b) => {
      if (sortBy.value === 'percentage') return a.percentage - b.percentage
      if (sortBy.value === 'title') return a.title.localeCompare(b.title, 'de')
      if (sortBy.value === 'date') {
        const ta = a.starts_at ? Date.parse(a.starts_at) : Number.POSITIVE_INFINITY
        const tb = b.starts_at ? Date.parse(b.starts_at) : Number.POSITIVE_INFINITY
        return ta - tb
      }
      const da = a.preparation_deadline ? Date.parse(a.preparation_deadline) : Number.POSITIVE_INFINITY
      const db = b.preparation_deadline ? Date.parse(b.preparation_deadline) : Number.POSITIVE_INFINITY
      return da - db
    })
  })

  watch(rows, (visible) => {
    if (!visible) return
    const valid = new Set(visible.map((row) => row.id))
    const pruned = selectedIds.value.filter((id) => valid.has(id))
    if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
  })

  watch(selectionMode, (enabled) => {
    if (!enabled) clearSelection()
  })

  const filteredFallbackRuns = computed(() => {
    const needle = search.value.trim().toLowerCase()
    return fallbackRuns.value.filter((run) =>
      [courseTitle(run), run.organisations?.name ?? ''].join(' ').toLowerCase().includes(needle),
    )
  })
  const hasExportableRows = computed(() =>
    Boolean(rows.value?.length || (isClient.value && filteredFallbackRuns.value.length)),
  )

  const activeFilters = computed(() => {
    const pills: Array<{ key: string; label: string; clear: () => void }> = []
    if (search.value.trim()) {
      pills.push({ key: 'search', label: `Suche: ${search.value.trim()}`, clear: () => (search.value = '') })
    }
    if (statusFilter.value !== 'all') {
      pills.push({
        key: 'status',
        label: `Status: ${progressLabels[statusFilter.value]}`,
        clear: () => (statusFilter.value = 'all'),
      })
    }
    if (companyFilter.value !== 'all') {
      pills.push({
        key: 'company',
        label: `Unternehmen: ${companyFilter.value}`,
        clear: () => (companyFilter.value = 'all'),
      })
    }
    if (responsibleFilter.value !== 'all') {
      pills.push({
        key: 'responsible',
        label: `Offen bei: ${readinessResponsibilities[responsibleFilter.value] ?? responsibleFilter.value}`,
        clear: () => (responsibleFilter.value = 'all'),
      })
    }
    if (checkFilter.value !== 'all') {
      pills.push({
        key: 'check',
        label: `Prüfpunkt: ${checkLabels[checkFilter.value as keyof typeof checkLabels] ?? checkFilter.value}`,
        clear: () => (checkFilter.value = 'all'),
      })
    }
    if (own.value) pills.push({ key: 'own', label: 'Meine Kurse', clear: () => (own.value = false) })
    if (past.value) pills.push({ key: 'past', label: 'Inkl. vergangene', clear: () => (past.value = false) })
    return pills
  })

  const activeFilterChips = computed<ActiveFilterChip[]>(() =>
    activeFilters.value.map(({ key, label }) => ({ key, label })),
  )

  function removeFilter(key: string) {
    activeFilters.value.find((pill) => pill.key === key)?.clear()
  }

  function resetFilters() {
    search.value = ''
    statusFilter.value = 'all'
    companyFilter.value = 'all'
    responsibleFilter.value = 'all'
    checkFilter.value = 'all'
    own.value = false
    past.value = false
    sortBy.value = 'deadline'
  }

  function toggleStatusKpi(target: ReadinessStatusFilter) {
    statusFilter.value = statusFilter.value === target ? 'all' : target
  }

  function setNextShiftKey(shiftKey: boolean) {
    nextShiftKey = shiftKey
  }

  function toggleSelect(id: string, checked: boolean) {
    const useShift = nextShiftKey
    nextShiftKey = false
    if (useShift && lastSelectedId.value && lastSelectedId.value !== id) {
      const ordered = (rows.value ?? []).map((row) => row.id)
      const startIdx = ordered.indexOf(lastSelectedId.value)
      const endIdx = ordered.indexOf(id)
      if (startIdx >= 0 && endIdx >= 0) {
        const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
        const next = new Set(selectedIds.value)
        for (let i = from; i <= to; i++) {
          const rangeId = ordered[i]
          if (!rangeId) continue
          if (checked) next.add(rangeId)
          else next.delete(rangeId)
        }
        selectedIds.value = [...next]
        lastSelectedId.value = id
        return
      }
    }
    selectedIds.value = checked
      ? selectedIds.value.includes(id)
        ? selectedIds.value
        : [...selectedIds.value, id]
      : selectedIds.value.filter((item) => item !== id)
    lastSelectedId.value = id
  }

  function selectAllVisible() {
    selectedIds.value = (rows.value ?? []).map((row) => row.id)
  }

  function clearSelection() {
    selectedIds.value = []
    lastSelectedId.value = ''
  }

  function exportReadinessCsv(onlySelected = false) {
    const source = rows.value
    if (source?.length) {
      const idSet = new Set(selectedIds.value)
      const list = onlySelected ? source.filter((row) => idSet.has(row.id)) : source
      if (!list.length) return
      downloadCsv(
        onlySelected ? 'luminovia-kursvorbereitung-auswahl.csv' : 'luminovia-kursvorbereitung.csv',
        ['Kurs', 'Unternehmen', 'Status', 'Fortschritt (%)', 'Erledigt', 'Erforderlich', 'Start', 'Frist'],
        list.map((row) => [
          row.title,
          row.organisation_name ?? '',
          progressLabels[row.status],
          row.percentage,
          row.completed_count,
          row.applicable_count,
          row.starts_at ? courseTime(row.starts_at, row.time_zone) : '',
          row.preparation_deadline ? courseTime(row.preparation_deadline, row.time_zone) : '',
        ]),
      )
      return
    }
    if (isClient.value && filteredFallbackRuns.value.length) {
      downloadCsv(
        'luminovia-kursvorbereitung.csv',
        ['Kurs', 'Unternehmen', 'Status', 'Start'],
        filteredFallbackRuns.value.map((run) => [
          courseTitle(run),
          run.organisations?.name ?? '',
          run.archived_at ? 'Archiviert' : run.published ? 'Veröffentlicht' : 'Entwurf',
          run.course_sessions[0] ? courseTime(run.course_sessions[0].starts_at, run.time_zone) : '',
        ]),
      )
    }
  }

  const companyFilterItems = computed(() => [
    selectItem('Alle Unternehmen', 'all'),
    ...companies.value.map((company) => selectItem(company, company)),
  ])
  const responsibleFilterItems = computed(() => [
    selectItem('Offen bei: Alle', 'all'),
    ...responsibleOptions.value.map((owner) => selectItem(readinessResponsibilities[owner] ?? owner, owner)),
  ])
  const checkFilterItems = computed(() => [
    selectItem('Alle Prüfpunkte', 'all'),
    ...checkOptions.value.map((code) =>
      selectItem(checkLabels[code as keyof typeof checkLabels] ?? code, code),
    ),
  ])
  const sortByItems = [
    selectItem('Frist', 'deadline'),
    selectItem('Starttermin', 'date'),
    selectItem('Fortschritt (%)', 'percentage'),
    selectItem('Titel (A–Z)', 'title'),
  ]
  function onSortByChange(value: unknown) {
    const next = fromSelectValue(value)
    if (next === 'deadline' || next === 'date' || next === 'percentage' || next === 'title') {
      sortBy.value = next
    }
  }

  return {
    actorId,
    own,
    search,
    statusFilter,
    companyFilter,
    responsibleFilter,
    checkFilter,
    sortBy,
    filterOpen,
    selectionMode,
    selectedIds,
    filterPresets,
    presetName,
    saveCurrentPreset,
    applyPreset,
    removePreset,
    popoverFilterCount,
    isClient,
    fallbackLoading,
    kpis,
    companies,
    responsibleOptions,
    checkOptions,
    rows,
    filteredFallbackRuns,
    hasExportableRows,
    activeFilters,
    activeFilterChips,
    removeFilter,
    resetFilters,
    toggleStatusKpi,
    setNextShiftKey,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    exportReadinessCsv,
    companyFilterItems,
    responsibleFilterItems,
    checkFilterItems,
    sortByItems,
    onSortByChange,
  }
}
