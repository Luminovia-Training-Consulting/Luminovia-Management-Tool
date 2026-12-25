import { computed, ref, shallowRef, watch } from 'vue'
import type { ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import { downloadCsv } from '~/lib/csv-export'
import type { ReviewRow, RowState } from '~/lib/exchange-review'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'

export type ReviewStatusFilter = 'all' | 'ready' | 'attention' | 'skip' | 'imported' | 'failed'

const statusFilterLabels: Record<Exclude<ReviewStatusFilter, 'all'>, string> = {
  ready: 'Status: Bereit',
  attention: 'Status: Hinweise / Konflikte',
  skip: 'Status: Übersprungen',
  imported: 'Status: Importiert',
  failed: 'Status: Fehlgeschlagen',
}

export const statusFilterItems: PortalSelectItem[] = [
  selectItem('Alle Einträge', 'all'),
  selectItem('Bereit', 'ready'),
  selectItem('Mit Hinweisen / Konflikten', 'attention'),
  selectItem('Übersprungen', 'skip'),
  selectItem('Importiert', 'imported'),
  selectItem('Fehlgeschlagen', 'failed'),
]

type UseExchangeReviewFiltersOptions = {
  getRows: () => ReviewRow[]
  getOutcomes: () => Record<string, RowState>
  getEnabledKeys: () => Set<string>
  getActions: () => Record<string, string>
  getGlobalCompanyName: () => string | null
}

export function useExchangeReviewFilters(options: UseExchangeReviewFiltersOptions) {
  const reviewSearch = ref('')
  const statusFilter = ref<ReviewStatusFilter>('all')
  const selectedKeys = shallowRef<string[]>([])
  const localFeedback = ref('')

  const activeFilterChips = computed<ActiveFilterChip[]>(() => {
    const chips: ActiveFilterChip[] = []
    const term = reviewSearch.value.trim()
    if (term) chips.push({ key: 'search', label: `Suche: ${term}` })
    if (statusFilter.value !== 'all') {
      chips.push({ key: 'status', label: statusFilterLabels[statusFilter.value] })
    }
    return chips
  })

  function removeFilterChip(key: string) {
    if (key === 'search') reviewSearch.value = ''
    else if (key === 'status') statusFilter.value = 'all'
  }

  function onStatusFilterChange(raw: unknown) {
    const value = fromSelectValue(raw)
    if (
      value === 'all' ||
      value === 'ready' ||
      value === 'attention' ||
      value === 'skip' ||
      value === 'imported' ||
      value === 'failed'
    ) {
      statusFilter.value = value
    }
  }

  watch(options.getRows, (nextRows) => {
    const outcomes = options.getOutcomes()
    const valid = new Set(
      nextRows.filter((row) => outcomes[row.key]?.status !== 'imported').map((row) => row.key),
    )
    const pruned = selectedKeys.value.filter((key) => valid.has(key))
    if (pruned.length !== selectedKeys.value.length) selectedKeys.value = pruned
  })

  const selectedSet = computed(() => new Set(selectedKeys.value))

  const kpis = computed(() => {
    const rows = options.getRows()
    const outcomes = options.getOutcomes()
    const enabledKeys = options.getEnabledKeys()
    const actions = options.getActions()
    let ready = 0
    let skipped = 0
    let imported = 0
    let failed = 0
    for (const row of rows) {
      const outcome = outcomes[row.key]?.status
      if (outcome === 'imported') imported++
      else if (outcome === 'failed') failed++
      if (enabledKeys.has(row.key)) ready++
      if ((actions[row.key] ?? 'skip') === 'skip') skipped++
    }
    return { total: rows.length, ready, skipped, imported, failed }
  })

  const filteredRows = computed(() => {
    const rows = options.getRows()
    const outcomes = options.getOutcomes()
    const enabledKeys = options.getEnabledKeys()
    const actions = options.getActions()
    const term = reviewSearch.value.trim().toLocaleLowerCase('de')
    return rows.filter((row) => {
      const outcome = outcomes[row.key]?.status
      const action = actions[row.key] ?? 'skip'
      const isEnabled = enabledKeys.has(row.key)
      const hasAttention = !isEnabled || row.matches.length > 0 || row.parallel || row.companyMismatch
      if (statusFilter.value === 'ready' && !isEnabled) return false
      if (statusFilter.value === 'attention' && !hasAttention) return false
      if (statusFilter.value === 'skip' && action !== 'skip') return false
      if (statusFilter.value === 'imported' && outcome !== 'imported') return false
      if (statusFilter.value === 'failed' && outcome !== 'failed') return false
      if (!term) return true
      return [
        row.title,
        row.name,
        row.companyName ?? row.sourceCompany ?? '',
        row.effectiveAssigneeName ?? row.person ?? '',
        row.key,
      ].some((text) => text.toLocaleLowerCase('de').includes(term))
    })
  })

  function toggleRowSelection(key: string, checked: boolean) {
    selectedKeys.value = checked
      ? selectedKeys.value.includes(key)
        ? selectedKeys.value
        : [...selectedKeys.value, key]
      : selectedKeys.value.filter((item) => item !== key)
    localFeedback.value = ''
  }

  function selectAllVisible() {
    const outcomes = options.getOutcomes()
    const enabledKeys = options.getEnabledKeys()
    selectedKeys.value = filteredRows.value
      .filter((row) => enabledKeys.has(row.key) && outcomes[row.key]?.status !== 'imported')
      .map((row) => row.key)
    localFeedback.value = ''
  }

  function clearSelection() {
    selectedKeys.value = []
    localFeedback.value = ''
  }

  function resetReviewFilters() {
    reviewSearch.value = ''
    statusFilter.value = 'all'
  }

  function currentTargetKeys(): ReadonlySet<string> | undefined {
    return selectedKeys.value.length ? new Set(selectedKeys.value) : undefined
  }

  function exportReviewCsv() {
    const list = selectedKeys.value.length
      ? filteredRows.value.filter((row) => selectedSet.value.has(row.key))
      : filteredRows.value
    if (!list.length) return
    const outcomes = options.getOutcomes()
    const enabledKeys = options.getEnabledKeys()
    const actions = options.getActions()
    const globalCompanyName = options.getGlobalCompanyName()
    downloadCsv(
      selectedKeys.value.length ? 'luminovia-import-pruefung-auswahl.csv' : 'luminovia-import-pruefung.csv',
      [
        'Titel',
        'Datei',
        'Unternehmen',
        'Kanal',
        'Dozent',
        'Aktion',
        'Bereit',
        'Hinweise',
        'Ergebnis',
        'Diagnose',
      ],
      list.map((row) => {
        const state = outcomes[row.key]
        const outcome = state?.status ?? ''
        const diagnostic = state?.issue?.message ?? row.issue?.message ?? ''
        const channel =
          row.effectiveAudience === 'company'
            ? 'Unternehmens-Pool'
            : row.effectiveAudience === 'marketplace'
              ? 'Stellenbörse'
              : ''
        const notes = [
          row.matches.length ? `${row.matches.length} Duplikat(e)` : '',
          row.parallel ? 'Parallel' : '',
          row.companyMismatch ? 'Unternehmensabweichung' : '',
        ]
          .filter(Boolean)
          .join(', ')
        return [
          row.title,
          row.name,
          row.companyName ?? row.sourceCompany ?? globalCompanyName ?? '',
          channel,
          row.effectiveAssigneeName ?? row.person ?? '',
          actions[row.key] ?? 'skip',
          enabledKeys.has(row.key) ? 'Ja' : 'Nein',
          notes,
          outcome,
          diagnostic,
        ]
      }),
    )
  }

  return {
    reviewSearch,
    statusFilter,
    selectedKeys,
    selectedSet,
    localFeedback,
    activeFilterChips,
    kpis,
    filteredRows,
    removeFilterChip,
    onStatusFilterChange,
    toggleRowSelection,
    selectAllVisible,
    clearSelection,
    resetReviewFilters,
    currentTargetKeys,
    exportReviewCsv,
  }
}
