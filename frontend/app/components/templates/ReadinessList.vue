<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import {
  readinessOverview,
  progressLabels,
  checkLabels,
  type ReadinessOverviewItem,
} from '~/lib/course-readiness'
import { coursePage, courseRequest, courseTime, courseTitle, type CourseSummary } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { sessionRequest } from '~/lib/order-request'
import { fetchPortalQuery } from '~/lib/query-client'
import {
  deleteFilterPreset,
  loadFilterPresets,
  saveFilterPreset,
  type FilterPreset,
} from '~/lib/saved-presets'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const portal = usePortal()
const { session } = usePortalAuth()
const actorId = computed(() => session.value?.user.id ?? '')
const past = ref(false)
const own = ref(false)
const search = ref('')
const statusFilter = ref<'all' | 'ready' | 'attention_required' | 'blocked' | 'completed'>('all')
const companyFilter = ref('all')
const responsibleFilter = ref('all')
const checkFilter = ref('all')
const sortBy = ref<'deadline' | 'date' | 'percentage' | 'title'>('deadline')
const filterOpen = ref(false)
const selectionMode = ref(false)
const selectedIds = shallowRef<string[]>([])
const lastSelectedId = ref('')
let nextShiftKey = false

type ReadinessFilterPreset = {
  search: string
  status: 'all' | 'ready' | 'attention_required' | 'blocked' | 'completed'
  company: string
  responsible: string
  check: string
  own: boolean
  past: boolean
  sort: 'deadline' | 'date' | 'percentage' | 'title'
}
const presetScope = 'readiness-list'
const filterPresets = shallowRef<FilterPreset<ReadinessFilterPreset>[]>([])
const presetName = ref('')

watch(
  actorId,
  (id) => {
    filterPresets.value = id ? loadFilterPresets<ReadinessFilterPreset>(presetScope, id) : []
  },
  { immediate: true },
)

function saveCurrentPreset() {
  const trimmed = presetName.value.trim()
  if (!trimmed || !actorId.value) return
  filterPresets.value = saveFilterPreset<ReadinessFilterPreset>(presetScope, actorId.value, trimmed, {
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
  filterPresets.value = deleteFilterPreset<ReadinessFilterPreset>(presetScope, actorId.value, id)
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

const { value, status, reload } = useCourseQuery(
  () => String(past.value),
  (ctx) => readinessOverview(ctx, past.value),
  { cacheKey: 'readiness-overview' },
)
const needsFallback = computed(() => Array.isArray(value.value) && value.value.length === 0)
const { roles } = useSessionRoles(() => needsFallback.value)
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

const responsibilities: Record<string, string> = {
  management: 'Verwaltung',
  company: 'Unternehmen',
  lecturer: 'Dozent:in',
  assignee: 'Zuständige Person',
}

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
    for (const check of openChecks(item)) found.add(check.responsible)
  }
  return [...found]
})

const checkOptions = computed(() => {
  const found = new Set<string>()
  for (const item of value.value ?? []) {
    for (const check of openChecks(item)) found.add(check.code)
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
    const pending = openChecks(item)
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
      label: `Offen bei: ${responsibilities[responsibleFilter.value] ?? responsibleFilter.value}`,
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

function toggleStatusKpi(target: 'all' | 'ready' | 'attention_required' | 'blocked' | 'completed') {
  statusFilter.value = statusFilter.value === target ? 'all' : target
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
function statusColor(state: string) {
  if (state === 'ready' || state === 'completed') return 'success'
  if (state === 'blocked') return 'error'
  return 'warning'
}
const companyFilterItems = computed(() => [
  selectItem('Alle Unternehmen', 'all'),
  ...companies.value.map((company) => selectItem(company, company)),
])
const responsibleFilterItems = computed(() => [
  selectItem('Offen bei: Alle', 'all'),
  ...responsibleOptions.value.map((owner) => selectItem(responsibilities[owner] ?? owner, owner)),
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
function isOverdue(row: ReadinessOverviewItem) {
  return Boolean(
    row.preparation_deadline &&
    row.status !== 'ready' &&
    row.status !== 'completed' &&
    Date.parse(row.preparation_deadline) < Date.parse(row.as_of),
  )
}
function ringStroke(state: string) {
  if (state === 'ready' || state === 'completed') return 'stroke-success'
  if (state === 'blocked') return 'stroke-danger'
  return 'stroke-calendar-yellow'
}
function openChecks(row: ReadinessOverviewItem) {
  return row.checks.filter((check) => check.applicable && !check.complete)
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-2.5 p-3 sm:p-4' }">
    <div v-if="value?.length" class="flex flex-wrap items-center gap-1.5" aria-label="Vorbereitungsstatus">
      <UButton
        size="sm"
        :color="statusFilter === 'all' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'all' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'all'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="toggleStatusKpi('all')"
      >
        Gesamt: {{ kpis.total }}
      </UButton>
      <UButton
        size="sm"
        :color="statusFilter === 'ready' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'ready' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'ready'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="toggleStatusKpi('ready')"
      >
        Bereit: {{ kpis.ready }}
      </UButton>
      <UButton
        size="sm"
        :color="statusFilter === 'attention_required' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'attention_required' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'attention_required'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="toggleStatusKpi('attention_required')"
      >
        {{ progressLabels.attention_required }}: {{ kpis.attention }}
      </UButton>
      <UButton
        size="sm"
        :color="statusFilter === 'blocked' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'blocked' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'blocked'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="toggleStatusKpi('blocked')"
      >
        Blockiert: {{ kpis.blocked }}
      </UButton>
      <UButton
        v-if="kpis.completed"
        size="sm"
        :color="statusFilter === 'completed' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'completed' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'completed'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="toggleStatusKpi('completed')"
      >
        Abgeschlossen: {{ kpis.completed }}
      </UButton>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="search"
        class="min-w-40 flex-1"
        label="Kurs oder Firma"
        placeholder="Kurs oder Firma suchen"
      />
      <UPopover
        v-model:open="filterOpen"
        :content="{ align: 'end', sideOffset: 8 }"
        :ui="{ content: 'w-80 p-4 sm:w-96' }"
      >
        <UButton
          type="button"
          :color="popoverFilterCount > 0 ? 'primary' : 'neutral'"
          :variant="popoverFilterCount > 0 ? 'soft' : 'outline'"
          size="sm"
          icon="i-lucide-sliders-horizontal"
          class="min-h-9 shrink-0 gap-1.5 rounded-full"
          :aria-expanded="filterOpen"
        >
          Filter
          <UBadge
            v-if="popoverFilterCount > 0"
            color="info"
            variant="subtle"
            class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
          >
            {{ popoverFilterCount }}
          </UBadge>
        </UButton>
        <template #content>
          <div class="grid gap-3">
            <div class="flex items-center justify-between">
              <p class="text-sm font-semibold">Filter &amp; Sortierung</p>
              <UButton
                v-if="popoverFilterCount > 0"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="min-h-0 h-auto px-2 py-1 text-xs"
                @click="resetFilters"
              >
                Zurücksetzen
              </UButton>
            </div>
            <div class="grid gap-2 border-b border-hairline/70 pb-3">
              <UCheckbox v-model="own" label="Meine Kurse" />
              <UCheckbox v-model="past" label="Vergangene einschließen" />
            </div>
            <label v-if="companies.length > 1" class="grid gap-1 text-xs font-medium text-muted-foreground">
              Unternehmen
              <USelect
                :model-value="toSelectValue(companyFilter)"
                :items="companyFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Unternehmen filtern"
                class="w-full"
                @update:model-value="companyFilter = fromSelectValue($event)"
              />
            </label>
            <label
              v-if="responsibleOptions.length"
              class="grid gap-1 text-xs font-medium text-muted-foreground"
            >
              Offen bei
              <USelect
                :model-value="toSelectValue(responsibleFilter)"
                :items="responsibleFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Offen bei filtern"
                class="w-full"
                @update:model-value="responsibleFilter = fromSelectValue($event)"
              />
            </label>
            <label v-if="checkOptions.length" class="grid gap-1 text-xs font-medium text-muted-foreground">
              Prüfpunkt
              <USelect
                :model-value="toSelectValue(checkFilter)"
                :items="checkFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Prüfpunkt filtern"
                class="w-full"
                @update:model-value="checkFilter = fromSelectValue($event)"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Sortierung
              <USelect
                :model-value="toSelectValue(sortBy)"
                :items="sortByItems"
                value-key="value"
                label-key="label"
                aria-label="Sortierung"
                class="w-full"
                @update:model-value="onSortByChange"
              />
            </label>
            <div v-if="actorId" class="grid gap-2 border-t border-hairline/70 pt-3">
              <p class="flex items-center gap-1.5 text-xs font-semibold text-muted-foreground">
                <UIcon name="i-lucide-bookmark" class="size-3.5" aria-hidden="true" />
                Gespeicherte Ansichten
              </p>
              <form class="flex items-center gap-1.5" @submit.prevent="saveCurrentPreset">
                <UInput
                  v-model="presetName"
                  placeholder="Name der Ansicht"
                  :maxlength="80"
                  aria-label="Filteransicht benennen"
                  class="min-w-0 flex-1"
                  :ui="{ base: 'min-h-8 h-8 text-xs' }"
                />
                <UButton
                  type="submit"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="min-h-9 rounded-full"
                  :disabled="!presetName.trim()"
                >
                  Speichern
                </UButton>
              </form>
              <div v-if="filterPresets.length" class="flex flex-wrap gap-1.5">
                <div
                  v-for="preset in filterPresets"
                  :key="preset.id"
                  class="inline-flex items-center gap-0.5 rounded-full border border-hairline bg-surface-muted/40 py-0.5 pl-2 pr-1"
                >
                  <UButton
                    type="button"
                    size="sm"
                    color="neutral"
                    variant="ghost"
                    class="min-h-6 h-6 rounded-full px-1.5 text-xs"
                    @click="applyPreset(preset)"
                  >
                    {{ preset.name }}
                  </UButton>
                  <UButton
                    type="button"
                    size="xs"
                    square
                    color="neutral"
                    variant="ghost"
                    icon="i-lucide-x"
                    class="min-h-5 size-5 rounded-full"
                    :aria-label="preset.name + ' löschen'"
                    @click="removePreset(preset.id)"
                  />
                </div>
              </div>
            </div>
          </div>
        </template>
      </UPopover>
      <UButton
        v-if="rows?.length"
        :color="selectionMode ? 'primary' : 'neutral'"
        :variant="selectionMode ? 'solid' : 'outline'"
        size="sm"
        icon="i-lucide-check-square"
        class="min-h-9 rounded-full"
        :class="
          selectionMode
            ? 'bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'
            : undefined
        "
        :aria-pressed="selectionMode"
        @click="selectionMode = !selectionMode"
      >
        Mehrfachauswahl
      </UButton>
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="min-h-9 rounded-full"
        :disabled="!hasExportableRows"
        @click="exportReadinessCsv(false)"
      >
        CSV-Export
      </UButton>
      <UButton
        color="primary"
        variant="soft"
        size="sm"
        square
        icon="i-lucide-refresh-cw"
        class="min-h-9 size-9 rounded-full"
        aria-label="Vorbereitung aktualisieren"
        @click="reload"
      />
    </div>
    <ActiveFilterChips :chips="activeFilterChips" @remove="removeFilter" @reset="resetFilters" />
    <div
      v-if="rows?.length && (selectionMode || selectedIds.length > 0)"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
      role="region"
      aria-label="Mehrfachauswahl"
    >
      <span class="font-medium text-muted-foreground tabular-nums">{{ selectedIds.length }} ausgewählt</span>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="min-h-9 rounded-full"
        @click="selectAllVisible"
      >
        Alle auswählen
      </UButton>
      <UButton
        v-if="selectedIds.length"
        size="sm"
        color="neutral"
        variant="ghost"
        class="min-h-9 rounded-full"
        @click="clearSelection"
      >
        Auswahl aufheben
      </UButton>
      <UButton
        v-if="selectedIds.length"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="min-h-9 rounded-full"
        @click="exportReadinessCsv(true)"
      >
        Auswahl CSV ({{ selectedIds.length }})
      </UButton>
    </div>
  </UCard>
  <AsyncState
    v-if="!rows || (needsFallback && fallbackLoading)"
    :state="!rows ? status : 'loading'"
    variant="cards"
    :count="4"
    @retry="reload"
  />
  <template v-else-if="!rows.length && isClient && filteredFallbackRuns.length">
    <p class="text-sm text-muted-foreground tabular-nums" aria-live="polite">
      {{ filteredFallbackRuns.length }} {{ filteredFallbackRuns.length === 1 ? 'Kurs' : 'Kurse' }}
    </p>
    <ul class="grid gap-4 md:grid-cols-2">
      <li v-for="run in filteredFallbackRuns" :key="run.id" class="list-row-virtual min-w-0">
        <article
          :class="
            cn(
              'grid h-full gap-4 rounded-2xl border border-hairline/90 p-5 text-sm shadow-xs',
              accentCardClass(featureAccent(run.id)),
            )
          "
        >
          <div class="flex items-start justify-between gap-2">
            <span
              :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', featureAccent(run.id).chip)"
            >
              <UIcon name="i-lucide-clipboard-check" class="size-5" aria-hidden="true" />
            </span>
            <UBadge
              :color="run.archived_at ? 'neutral' : run.published ? 'success' : 'neutral'"
              :variant="run.archived_at ? 'outline' : run.published ? 'subtle' : 'soft'"
            >
              {{ run.archived_at ? 'Archiviert' : run.published ? 'Veröffentlicht' : 'Entwurf' }}
            </UBadge>
          </div>
          <div class="grid min-w-0 gap-1 wrap-anywhere">
            <h3 class="font-display text-lg leading-snug font-bold tracking-tight">
              {{ courseTitle(run) }}
            </h3>
            <p v-if="run.organisations?.name" class="text-muted-foreground">{{ run.organisations.name }}</p>
            <p v-if="run.course_sessions[0]" class="inline-flex items-center gap-2 tabular-nums">
              <UIcon
                name="i-lucide-calendar-days"
                :class="cn('size-4 shrink-0', featureAccent(run.id).ink)"
                aria-hidden="true"
              />
              {{ courseTime(run.course_sessions[0].starts_at, run.time_zone) }}
            </p>
          </div>
          <div class="mt-auto flex flex-wrap gap-2">
            <UButton
              :to="'/readiness/' + run.id"
              size="sm"
              color="warning"
              variant="outline"
              class="min-h-9 rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
            >
              Vorbereitung öffnen
            </UButton>
            <UButton
              :to="{ path: '/courses', query: { run: run.id } }"
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-external-link"
              class="min-h-9 rounded-full"
            >
              Kurs öffnen
            </UButton>
          </div>
        </article>
      </li>
    </ul>
  </template>
  <div v-else-if="!rows.length" class="grid justify-items-center gap-3 py-4">
    <AsyncState
      state="empty"
      :message="
        value?.length
          ? 'Keine Kurse entsprechen den aktuellen Filtern.'
          : 'Keine Kurse in der Vorbereitung gefunden.'
      "
    />
    <UButton
      v-if="activeFilters.length"
      color="neutral"
      variant="outline"
      size="sm"
      class="min-h-9 rounded-full"
      @click="resetFilters"
    >
      Filter zurücksetzen
    </UButton>
  </div>
  <template v-else>
    <p class="text-sm text-muted-foreground tabular-nums" aria-live="polite">
      {{ rows.length }} {{ rows.length === 1 ? 'Kurs' : 'Kurse' }}
    </p>
    <ul class="grid gap-4 md:grid-cols-2">
      <li v-for="row in rows" :key="row.id" class="list-row-virtual relative min-w-0">
        <div
          :class="
            cn(
              'group grid h-full gap-4 rounded-2xl border border-hairline/90 p-5 text-sm shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:shadow-md',
              accentCardClass(featureAccent(row.id)),
            )
          "
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex items-center gap-2">
              <span
                v-if="selectionMode || selectedIds.length > 0"
                class="shrink-0"
                @pointerdown="nextShiftKey = $event.shiftKey"
              >
                <UCheckbox
                  :model-value="selectedIds.includes(row.id)"
                  :aria-label="row.title + ' auswählen'"
                  class="min-h-6 gap-0"
                  @update:model-value="toggleSelect(row.id, $event === true)"
                />
              </span>
              <span
                :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', featureAccent(row.id).chip)"
              >
                <UIcon name="i-lucide-clipboard-check" class="size-5" aria-hidden="true" />
              </span>
            </div>
            <UBadge :color="statusColor(row.status)" variant="subtle" class="tabular-nums font-semibold">
              {{ progressLabels[row.status] }} · {{ row.percentage }} %
            </UBadge>
          </div>
          <NuxtLink
            :to="'/readiness/' + row.id"
            class="grid min-w-0 gap-3 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
          >
            <div class="grid min-w-0 gap-1 wrap-anywhere">
              <h3 class="font-display text-lg leading-snug font-bold tracking-tight group-hover:text-primary">
                {{ row.title }}
              </h3>
              <p class="text-muted-foreground">{{ row.organisation_name ?? 'Freier Kurs' }}</p>
              <p v-if="row.starts_at" class="inline-flex items-center gap-2 tabular-nums">
                <UIcon
                  name="i-lucide-calendar-days"
                  :class="cn('size-4 shrink-0', featureAccent(row.id).ink)"
                  aria-hidden="true"
                />
                {{ courseTime(row.starts_at, row.time_zone) }}
              </p>
              <p
                v-if="row.preparation_deadline"
                class="inline-flex flex-wrap items-center gap-2 text-muted-foreground tabular-nums"
              >
                <UIcon
                  name="i-lucide-hourglass"
                  :class="cn('size-4 shrink-0', featureAccent(row.id).ink)"
                  aria-hidden="true"
                />
                <span>Vorbereiten bis {{ courseTime(row.preparation_deadline, row.time_zone) }}</span>
                <UBadge v-if="isOverdue(row)" color="error" variant="subtle" class="text-xs"
                  >Überfällig</UBadge
                >
              </p>
            </div>
            <div class="flex items-center gap-4">
              <ProgressRing
                :value="row.percentage"
                :label="row.title + ' Fortschritt'"
                :stroke-class="ringStroke(row.status)"
              />
              <p class="font-medium tabular-nums">
                {{ row.completed_count }} von {{ row.applicable_count }} Schritten erledigt
              </p>
            </div>
            <ul v-if="openChecks(row).length" class="grid gap-1 text-muted-foreground">
              <li
                v-for="check in openChecks(row).slice(0, 3)"
                :key="check.code"
                class="flex items-center gap-2"
              >
                <span aria-hidden="true" class="size-1.5 shrink-0 rounded-full bg-warning" />
                {{ checkLabels[check.code] }} · {{ responsibilities[check.responsible] }}
              </li>
              <li v-if="openChecks(row).length > 3" class="pt-0.5">
                <UBadge color="neutral" variant="outline" class="text-xs tabular-nums">
                  +{{ openChecks(row).length - 3 }} weitere
                </UBadge>
              </li>
            </ul>
          </NuxtLink>
          <div class="mt-auto flex flex-wrap gap-2 pt-1">
            <UButton
              :to="'/readiness/' + row.id"
              size="sm"
              color="warning"
              variant="outline"
              class="min-h-9 rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
            >
              Vorbereitung öffnen
            </UButton>
            <UButton
              :to="{ path: '/courses', query: { run: row.id } }"
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-external-link"
              class="min-h-9 rounded-full"
            >
              Kurs öffnen
            </UButton>
          </div>
        </div>
      </li>
    </ul>
  </template>
</template>
