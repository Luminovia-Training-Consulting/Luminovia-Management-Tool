<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  classifyCourseLifecycleSection,
  courseOfferBadge,
  courseStatus,
  courseTime,
  lifecycleSections,
  offerFilters,
  phaseFilters,
  type CourseEntry,
  type CourseFailure,
  type CourseLifecycleSection,
  type CourseSortKey,
} from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import type { FilterPreset } from '~/lib/saved-presets'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import ActiveFilterChips from '~/components/molecules/ActiveFilterChips.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'

interface BulkMenuItem {
  key: string
  label: string
  disabled?: boolean
  destructive?: boolean
  separatorBefore?: boolean
}

const props = defineProps<{
  total: number
  filtered: CourseEntry[]
  selected: string
  loading: boolean
  more: boolean
  failure?: CourseFailure
  canPlan: boolean
  canArchive?: boolean
  showActions?: boolean
  lecturers: string[]
  companies: string[]
  canFilterMine: boolean
  templateFilter?: string
  templateFilterLabel?: string
  selectionMode?: boolean
  selectedIds?: ReadonlySet<string>
  bulkBusy?: boolean
  bulkNotice?: { tone: 'success' | 'warning' | 'destructive'; message: string }
  canBulkArchive?: boolean
  canBulkRestore?: boolean
  selectedActiveCount?: number
  selectedArchivedCount?: number
  selectedPublishableCount?: number
  selectedUnpublishableCount?: number
  presets?: readonly FilterPreset<unknown>[]
}>()

const search = defineModel<string>('search', { required: true })
const status = defineModel<string>('status', { required: true })
const offer = defineModel<string>('offer', { required: true })
const lecturer = defineModel<string>('lecturer', { required: true })
const company = defineModel<string>('company', { required: true })
const phase = defineModel<string>('phase', { required: true })
const sort = defineModel<CourseSortKey>('sort', { default: 'date' })
const mine = defineModel<boolean>('mine', { required: true })

const filterOpen = ref(false)
const collapsed = ref<Record<CourseLifecycleSection, boolean>>({
  draft: false,
  open: false,
  filled: false,
  past: false,
})

const statusLabels: Record<string, string> = {
  published: 'Veröffentlicht',
  draft: 'Entwurf',
  archived: 'Archiviert',
}

const sortLabels: Record<Exclude<CourseSortKey, 'date'>, string> = {
  title: 'Titel (A–Z)',
  company: 'Unternehmen (A–Z)',
  status: 'Status',
}

const lecturerItems = computed(() => [
  selectItem('Alle Dozenten', 'all'),
  ...props.lecturers.map((name) => selectItem(name, name)),
])
const companyItems = computed(() => [
  selectItem('Alle Unternehmen', 'all'),
  ...props.companies.map((name) => selectItem(name, name)),
])
const phaseItems = [
  selectItem('Alle Phasen', 'all'),
  ...Object.entries(phaseFilters).map(([key, label]) => selectItem(label, key)),
]
const offerItems = [
  selectItem('Alle Angebotsstatus', 'all'),
  ...Object.entries(offerFilters).map(([key, label]) => selectItem(label, key)),
]
const statusItems = [
  selectItem('Alle Status', 'all'),
  selectItem('Veröffentlicht', 'published'),
  selectItem('Entwurf', 'draft'),
  selectItem('Archiviert', 'archived'),
]
const sortItems = [
  selectItem('Startdatum (nächste zuerst)', 'date'),
  selectItem('Titel (A–Z)', 'title'),
  selectItem('Unternehmen (A–Z)', 'company'),
  selectItem('Status', 'status'),
]

function bulkNoticeColor(tone: 'success' | 'warning' | 'destructive'): 'success' | 'warning' | 'error' {
  return tone === 'destructive' ? 'error' : tone
}

const selectedCount = computed(() => props.selectedIds?.size ?? 0)
const showBulkBar = computed(
  () => !props.failure && props.canPlan && (props.selectionMode || selectedCount.value > 0),
)
const popoverFilterCount = computed(() => {
  let count = 0
  if (lecturer.value !== 'all') count++
  if (company.value !== 'all') count++
  if (phase.value !== 'all') count++
  if (offer.value !== 'all') count++
  if (status.value !== 'all') count++
  if (sort.value !== 'date') count++
  return count
})

const hasExplicitFilter = computed(
  () =>
    Boolean(search.value.trim()) ||
    Boolean(props.templateFilter) ||
    status.value !== 'all' ||
    offer.value !== 'all' ||
    lecturer.value !== 'all' ||
    company.value !== 'all' ||
    phase.value !== 'all' ||
    mine.value,
)

const groupedSections = computed(() => {
  const now = Date.now()
  const buckets: Record<CourseLifecycleSection, CourseEntry[]> = {
    draft: [],
    open: [],
    filled: [],
    past: [],
  }
  for (const entry of props.filtered) {
    buckets[classifyCourseLifecycleSection(entry.row, now)].push(entry)
  }
  const sections = lifecycleSections.map((meta) => ({
    ...meta,
    entries: buckets[meta.key],
  }))
  return hasExplicitFilter.value ? sections.filter((section) => section.entries.length > 0) : sections
})

function toggleSection(key: CourseLifecycleSection) {
  collapsed.value = { ...collapsed.value, [key]: !collapsed.value[key] }
}

const kpis = computed(() => {
  const now = Date.now()
  let published = 0
  let filled = 0
  let drafts = 0
  for (const entry of props.filtered) {
    const label = courseStatus(entry.row)
    if (label === 'Veröffentlicht') published++
    else if (label === 'Entwurf') drafts++
    if (courseOfferBadge(entry.row, now).label === 'Besetzt') filled++
  }
  return { published, filled, drafts }
})

type ActiveFilterChip = { key: string; label: string; clear: () => void }

const activeFilters = computed<ActiveFilterChip[]>(() => {
  const chips: ActiveFilterChip[] = []
  if (props.templateFilter) {
    chips.push({
      key: 'template',
      label: props.templateFilterLabel || `Vorlage: ${props.templateFilter.slice(0, 8)}…`,
      clear: () => emit('clearTemplate'),
    })
  }
  const trimmedSearch = search.value.trim()
  if (trimmedSearch) {
    chips.push({ key: 'search', label: `Suche: „${trimmedSearch}“`, clear: () => (search.value = '') })
  }
  if (status.value !== 'all') {
    chips.push({
      key: 'status',
      label: `Status: ${statusLabels[status.value] ?? status.value}`,
      clear: () => (status.value = 'all'),
    })
  }
  if (offer.value !== 'all') {
    const label = offerFilters[offer.value as keyof typeof offerFilters] ?? offer.value
    chips.push({ key: 'offer', label: `Angebot: ${label}`, clear: () => (offer.value = 'all') })
  }
  if (lecturer.value !== 'all') {
    chips.push({
      key: 'lecturer',
      label: `Dozent: ${lecturer.value}`,
      clear: () => (lecturer.value = 'all'),
    })
  }
  if (company.value !== 'all') {
    chips.push({
      key: 'company',
      label: `Unternehmen: ${company.value}`,
      clear: () => (company.value = 'all'),
    })
  }
  if (phase.value !== 'all') {
    const label = phaseFilters[phase.value as keyof typeof phaseFilters] ?? phase.value
    chips.push({ key: 'phase', label: `Phase: ${label}`, clear: () => (phase.value = 'all') })
  }
  if (mine.value) {
    chips.push({ key: 'mine', label: 'Meine Kurse', clear: () => (mine.value = false) })
  }
  if (sort.value !== 'date') {
    chips.push({
      key: 'sort',
      label: `Sortierung: ${sortLabels[sort.value]}`,
      clear: () => (sort.value = 'date'),
    })
  }
  return chips
})

function resetFilters() {
  search.value = ''
  status.value = 'all'
  offer.value = 'all'
  lecturer.value = 'all'
  company.value = 'all'
  phase.value = 'all'
  mine.value = false
  sort.value = 'date'
  if (props.templateFilter) emit('clearTemplate')
}

function sessionBounds(entry: CourseEntry): { start: string; end: string } {
  const first = entry.row.course_sessions[0]
  if (!first) return { start: '', end: '' }
  let minStart = first.starts_at
  let minStartMs = Date.parse(minStart)
  let maxEnd = first.ends_at
  let maxEndMs = Date.parse(maxEnd)
  for (const slot of entry.row.course_sessions) {
    const startMs = Date.parse(slot.starts_at)
    const endMs = Date.parse(slot.ends_at)
    if (startMs < minStartMs) {
      minStartMs = startMs
      minStart = slot.starts_at
    }
    if (endMs > maxEndMs) {
      maxEndMs = endMs
      maxEnd = slot.ends_at
    }
  }
  return {
    start: courseTime(minStart, entry.row.time_zone),
    end: courseTime(maxEnd, entry.row.time_zone),
  }
}

function exportCoursesCsv(selectedOnly = false) {
  const now = Date.now()
  const source =
    selectedOnly && props.selectedIds?.size
      ? props.filtered.filter((entry) => props.selectedIds!.has(entry.row.id))
      : props.filtered
  const rows = source.map((entry) => {
    const { start, end } = sessionBounds(entry)
    const location = entry.row.venue?.trim() || (entry.row.delivery_type === 'online' ? 'Online' : '')
    return [
      entry.title,
      entry.row.organisations?.name ?? '',
      entry.lecturers.join(', '),
      courseStatus(entry.row),
      courseOfferBadge(entry.row, now).label,
      start,
      end,
      location,
    ]
  })
  downloadCsv(
    selectedOnly ? 'luminovia-kurse-auswahl.csv' : 'luminovia-kurse.csv',
    ['Titel', 'Unternehmen', 'Dozenten', 'Status', 'Angebotsstatus', 'Start', 'Ende', 'Ort'],
    rows,
  )
}

function updateSort(value: unknown) {
  if (value === 'date' || value === 'title' || value === 'company' || value === 'status') {
    sort.value = value
  }
}

const presetName = ref('')
function submitPreset() {
  const trimmed = presetName.value.trim()
  if (!trimmed) return
  emit('savePreset', trimmed)
  presetName.value = ''
}

const bulkMenuItems = computed<BulkMenuItem[]>(() => [
  ...(selectedCount.value > 0
    ? [
        {
          key: 'csv',
          label: `Auswahl CSV (${selectedCount.value})`,
          disabled: Boolean(props.bulkBusy),
        },
        {
          key: 'json',
          label: `Auswahl JSON (${selectedCount.value})`,
          disabled: Boolean(props.bulkBusy),
        },
      ]
    : []),
  ...((props.selectedPublishableCount ?? 0) > 0
    ? [
        {
          key: 'publish',
          label: `Veröffentlichen (${props.selectedPublishableCount ?? 0})`,
          disabled: Boolean(props.bulkBusy),
          separatorBefore: true,
        },
      ]
    : []),
  ...((props.selectedUnpublishableCount ?? 0) > 0
    ? [
        {
          key: 'unpublish',
          label: `Auf Entwurf (${props.selectedUnpublishableCount ?? 0})`,
          disabled: Boolean(props.bulkBusy),
        },
      ]
    : []),
  ...(selectedCount.value > 0
    ? [
        {
          key: 'duplicate',
          label: `Duplizieren (${selectedCount.value})`,
          disabled: Boolean(props.bulkBusy),
        },
      ]
    : []),
  ...((props.selectedActiveCount ?? 0) > 0
    ? [
        {
          key: 'archive',
          label: `Archivieren (${props.selectedActiveCount ?? 0})`,
          disabled: Boolean(props.bulkBusy || !props.canBulkArchive),
          separatorBefore: true,
        },
      ]
    : []),
  ...((props.selectedArchivedCount ?? 0) > 0
    ? [
        {
          key: 'restore',
          label: `Wiederherstellen (${props.selectedArchivedCount ?? 0})`,
          disabled: Boolean(props.bulkBusy || !props.canBulkRestore),
        },
      ]
    : []),
  ...(selectedCount.value > 0
    ? [
        {
          key: 'delete',
          label: `Endgültig löschen (${selectedCount.value > 10 ? 'max. 10' : selectedCount.value})`,
          destructive: true,
          disabled: Boolean(props.bulkBusy || selectedCount.value > 10),
          separatorBefore: true,
        },
      ]
    : []),
])

function handleBulkMenu(key: string) {
  if (key === 'csv') exportCoursesCsv(true)
  else if (key === 'json') emit('requestBulkJsonExport')
  else if (key === 'publish') emit('requestBulkPublish', true)
  else if (key === 'unpublish') emit('requestBulkPublish', false)
  else if (key === 'duplicate') emit('requestBulkDuplicate')
  else if (key === 'archive') emit('requestBulkArchive', 'archive')
  else if (key === 'restore') emit('requestBulkArchive', 'restore')
  else if (key === 'delete') emit('requestBulkDeletePreview')
}

const emit = defineEmits<{
  refresh: []
  select: [id: string]
  retry: []
  loadMore: []
  clearTemplate: []
  toggleSelectionMode: []
  toggleSelect: [id: string, shiftKey?: boolean]
  selectAllVisible: []
  clearSelection: []
  requestBulkArchive: [mode: 'archive' | 'restore']
  requestBulkPublish: [publish: boolean]
  requestBulkDuplicate: []
  requestBulkJsonExport: []
  requestBulkDeletePreview: []
  quickDuplicate: [id: string]
  quickPublish: [id: string, publish: boolean]
  quickArchive: [id: string, archive: boolean]
  quickEdit: [id: string]
  quickDelete: [id: string]
  savePreset: [name: string]
  applyPreset: [id: string]
  deletePreset: [id: string]
}>()
</script>

<template>
  <section class="grid min-w-0 flex-1 gap-6" aria-label="Kursübersicht">
    <PageHeader
      :level="2"
      accent="peach"
      title="Kursübersicht"
      description="Durchführungen filtern, planen und direkt in den Kursraum wechseln."
    >
      <template #actions>
        <UBadge
          as="span"
          color="neutral"
          variant="soft"
          class="rounded-full bg-default/80 px-3 py-1.5 text-xs font-semibold tabular-nums text-muted ring-1 ring-hairline/80"
          aria-live="polite"
        >
          {{ filtered.length }} von {{ total }} geladenen Kursen
        </UBadge>
        <UButton
          v-if="canPlan && !failure"
          :color="selectionMode ? 'primary' : 'neutral'"
          :variant="selectionMode ? 'solid' : 'outline'"
          size="sm"
          icon="i-lucide-square-check"
          class="shrink-0 rounded-full"
          :class="
            selectionMode &&
            'btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'
          "
          :disabled="bulkBusy"
          :aria-pressed="selectionMode"
          @click="emit('toggleSelectionMode')"
        >
          Mehrfachauswahl
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="shrink-0 rounded-full"
          :disabled="!filtered.length"
          @click="exportCoursesCsv(false)"
        >
          CSV-Export
        </UButton>
        <UButton
          square
          color="primary"
          variant="soft"
          icon="i-lucide-refresh-cw"
          class="size-11 shrink-0 rounded-full"
          aria-label="Kurse aktualisieren"
          :disabled="loading"
          @click="emit('refresh')"
        />
      </template>
    </PageHeader>
    <slot name="removal" />
    <UAlert
      v-if="bulkNotice"
      :color="bulkNoticeColor(bulkNotice.tone)"
      variant="subtle"
      role="status"
      :description="bulkNotice.message"
    />
    <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-3 p-4' }">
      <div v-if="canPlan || showActions" class="flex flex-wrap items-center gap-2">
        <slot name="actions" />
      </div>
      <div class="flex flex-wrap items-center gap-2.5">
        <SearchField
          v-model="search"
          class="min-w-0 flex-1 basis-64"
          label="Geladene Kurse durchsuchen"
          placeholder="Kurs, Firma, Dozent, Ort oder Auftrag suchen"
        />
        <UButton
          v-if="canFilterMine"
          :color="mine ? 'primary' : 'neutral'"
          :variant="mine ? 'solid' : 'outline'"
          size="sm"
          class="shrink-0 rounded-full"
          :class="
            mine &&
            'btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'
          "
          :aria-pressed="mine"
          @click="mine = !mine"
        >
          Meine Kurse
        </UButton>
        <UPopover v-model:open="filterOpen" :content="{ align: 'end' }" :ui="{ content: 'w-80 p-4 sm:w-96' }">
          <UButton
            type="button"
            :color="popoverFilterCount > 0 ? 'primary' : 'neutral'"
            :variant="popoverFilterCount > 0 ? 'soft' : 'outline'"
            size="sm"
            icon="i-lucide-sliders-horizontal"
            class="shrink-0 gap-1.5 rounded-full"
            :aria-expanded="filterOpen"
          >
            Filter &amp; Sortierung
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
                  class="h-auto min-h-0 px-2 py-1 text-xs"
                  @click="resetFilters"
                >
                  Zurücksetzen
                </UButton>
              </div>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Dozent
                <USelect
                  :model-value="lecturer"
                  :items="lecturerItems"
                  aria-label="Dozent"
                  class="w-full"
                  @update:model-value="lecturer = fromSelectValue($event)"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Unternehmen
                <USelect
                  :model-value="company"
                  :items="companyItems"
                  aria-label="Unternehmen"
                  class="w-full"
                  @update:model-value="company = fromSelectValue($event)"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Phase
                <USelect
                  :model-value="phase"
                  :items="phaseItems"
                  aria-label="Phase"
                  class="w-full"
                  @update:model-value="phase = fromSelectValue($event)"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Angebotsstatus
                <USelect
                  :model-value="offer"
                  :items="offerItems"
                  aria-label="Angebotsstatus"
                  class="w-full"
                  @update:model-value="offer = fromSelectValue($event)"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Kursstatus
                <USelect
                  :model-value="status"
                  :items="statusItems"
                  aria-label="Kursstatus"
                  class="w-full"
                  @update:model-value="status = fromSelectValue($event)"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Sortierung
                <USelect
                  :model-value="sort"
                  :items="sortItems"
                  aria-label="Kurse sortieren"
                  class="w-full"
                  @update:model-value="updateSort"
                />
              </label>
              <div class="grid gap-2 border-t border-hairline/70 pt-3">
                <p class="flex items-center gap-1.5 text-xs font-semibold text-muted">
                  <UIcon name="i-lucide-bookmark" class="size-3.5" aria-hidden="true" />
                  Gespeicherte Ansichten
                </p>
                <form class="flex items-center gap-1.5" @submit.prevent="submitPreset">
                  <UInput
                    v-model="presetName"
                    placeholder="Name der Ansicht"
                    :maxlength="80"
                    aria-label="Filteransicht benennen"
                    class="min-w-0 flex-1"
                    :ui="{ base: 'h-8 min-h-8 text-xs' }"
                  />
                  <UButton
                    type="submit"
                    size="sm"
                    color="neutral"
                    variant="outline"
                    class="rounded-full"
                    :disabled="!presetName.trim()"
                  >
                    Speichern
                  </UButton>
                </form>
                <div v-if="presets?.length" class="flex flex-wrap gap-1.5">
                  <div
                    v-for="preset in presets"
                    :key="preset.id"
                    class="inline-flex items-center gap-0.5 rounded-full border border-hairline bg-surface-muted/40 pl-2 pr-1 py-0.5"
                  >
                    <UButton
                      type="button"
                      size="sm"
                      color="neutral"
                      variant="ghost"
                      class="h-6 min-h-6 rounded-full px-1.5 text-xs"
                      @click="emit('applyPreset', preset.id)"
                    >
                      {{ preset.name }}
                    </UButton>
                    <UButton
                      type="button"
                      square
                      size="xs"
                      color="neutral"
                      variant="ghost"
                      icon="i-lucide-x"
                      class="size-5 min-h-5 rounded-full"
                      :aria-label="preset.name + ' löschen'"
                      @click="emit('deletePreset', preset.id)"
                    />
                  </div>
                </div>
              </div>
            </div>
          </template>
        </UPopover>
      </div>
      <div v-if="$slots.export" class="min-w-0">
        <slot name="export" />
      </div>
      <div
        v-if="!failure"
        class="flex flex-wrap items-center gap-2 border-t border-hairline/70 pt-3"
        aria-label="Kurs-Kennzahlen"
      >
        <UBadge color="info" variant="subtle" class="tabular-nums"
          >Veröffentlicht: {{ kpis.published }}</UBadge
        >
        <UBadge color="success" variant="subtle" class="tabular-nums">Besetzt: {{ kpis.filled }}</UBadge>
        <UBadge color="neutral" variant="subtle" class="tabular-nums">Entwürfe: {{ kpis.drafts }}</UBadge>
      </div>
      <ActiveFilterChips
        :chips="activeFilters"
        @remove="(key) => activeFilters.find((chip) => chip.key === key)?.clear()"
        @reset="resetFilters"
      />
    </UCard>
    <BulkSelectionBar
      :count="selectedCount"
      :total="filtered.length"
      :label="selectedCount === 1 ? '1 Kurs ausgewählt' : `${selectedCount} Kurse ausgewählt`"
      :busy="bulkBusy"
      :always-show="showBulkBar"
      :items="bulkMenuItems"
      actions-label="Aktionen"
      @select-all="emit('selectAllVisible')"
      @clear="emit('clearSelection')"
      @action="handleBulkMenu"
    >
      <span v-if="selectedCount > 10" class="text-xs text-muted">
        Endgültiges Löschen ist auf maximal 10 Kurse pro Vorgang begrenzt.
      </span>
    </BulkSelectionBar>
    <div v-if="filtered.length" class="grid gap-5">
      <UCollapsible
        v-for="group in groupedSections"
        :key="group.key"
        as="section"
        :open="!collapsed[group.key]"
        class="grid min-w-0 gap-3"
        :aria-label="group.label"
        @update:open="toggleSection(group.key)"
      >
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          class="flex h-auto min-h-11 w-full items-center justify-between gap-2 rounded-xl border border-hairline/70 bg-default/60 px-4 py-2.5 text-left hover:bg-surface-muted/40"
        >
          <span class="flex items-center gap-2.5">
            <span class="font-display text-sm font-bold tracking-tight text-default">{{ group.label }}</span>
            <UBadge color="neutral" variant="subtle" class="tabular-nums">{{ group.entries.length }}</UBadge>
          </span>
          <UIcon
            name="i-lucide-chevron-down"
            class="size-4 shrink-0 text-muted transition-transform duration-150"
            :class="collapsed[group.key] ? '-rotate-90' : ''"
            aria-hidden="true"
          />
        </UButton>
        <template #content>
          <ul
            v-if="group.entries.length"
            class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4"
          >
            <li v-for="entry in group.entries" :key="entry.row.id" class="flex min-w-0 flex-col">
              <CourseRow
                :entry="entry"
                :active="entry.row.id === selected"
                :selectable="canPlan && !failure"
                :can-archive="Boolean(canArchive)"
                :selected="!!selectedIds?.has(entry.row.id)"
                :busy="bulkBusy"
                @toggle-select="(id, shift) => emit('toggleSelect', id, shift)"
                @select="selectionMode ? emit('toggleSelect', $event, false) : emit('select', $event)"
                @duplicate="emit('quickDuplicate', $event)"
                @toggle-publish="(id, publish) => emit('quickPublish', id, publish)"
                @toggle-archive="(id, archive) => emit('quickArchive', id, archive)"
                @edit-course="emit('quickEdit', $event)"
                @delete-course="emit('quickDelete', $event)"
              />
            </li>
          </ul>
          <p v-else class="rounded-xl border border-dashed border-hairline px-4 py-3 text-xs text-muted">
            Keine Kurse in diesem Bereich.
          </p>
        </template>
      </UCollapsible>
    </div>
    <AsyncState v-if="failure" :state="failure" @retry="emit('retry')" />
    <AsyncState v-else-if="loading" state="loading" :variant="filtered.length ? 'inline' : 'cards'" />
    <AsyncState
      v-else-if="!filtered.length"
      state="empty"
      :message="
        search ||
        status !== 'all' ||
        offer !== 'all' ||
        lecturer !== 'all' ||
        company !== 'all' ||
        phase !== 'all' ||
        mine ||
        templateFilter
          ? 'Kein Treffer in den geladenen Kursen.'
          : 'Keine Kurse verfügbar.'
      "
    />
    <InfiniteSentinel v-if="more && !loading && !failure" @visible="emit('loadMore')" />
  </section>
</template>
