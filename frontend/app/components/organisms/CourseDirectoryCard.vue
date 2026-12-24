<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  Archive,
  Bookmark,
  CheckSquare,
  ChevronDown,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileJson,
  MoreHorizontal,
  RefreshCw,
  SlidersHorizontal,
  Trash2,
  X,
} from 'lucide-vue-next'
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
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import Input from '~/components/ui/Input.vue'
import Popover from '~/components/ui/Popover.vue'
import Select from '~/components/ui/Select.vue'

const props = defineProps<{
  total: number
  filtered: CourseEntry[]
  selected: string
  loading: boolean
  more: boolean
  failure?: CourseFailure
  canPlan: boolean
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

function updateSort(value: string | undefined) {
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

const bulkMenuItems = computed<MenuActionItem[]>(() => [
  ...(selectedCount.value > 0
    ? [
        {
          key: 'csv',
          label: `Auswahl CSV (${selectedCount.value})`,
          icon: Download,
          disabled: Boolean(props.bulkBusy),
        } satisfies MenuActionItem,
        {
          key: 'json',
          label: `Auswahl JSON (${selectedCount.value})`,
          icon: FileJson,
          disabled: Boolean(props.bulkBusy),
        } satisfies MenuActionItem,
      ]
    : []),
  ...((props.selectedPublishableCount ?? 0) > 0
    ? [
        {
          key: 'publish',
          label: `Veröffentlichen (${props.selectedPublishableCount ?? 0})`,
          icon: Eye,
          disabled: Boolean(props.bulkBusy),
          separatorBefore: true,
        } satisfies MenuActionItem,
      ]
    : []),
  ...((props.selectedUnpublishableCount ?? 0) > 0
    ? [
        {
          key: 'unpublish',
          label: `Auf Entwurf (${props.selectedUnpublishableCount ?? 0})`,
          icon: EyeOff,
          disabled: Boolean(props.bulkBusy),
        } satisfies MenuActionItem,
      ]
    : []),
  ...(selectedCount.value > 0
    ? [
        {
          key: 'duplicate',
          label: `Duplizieren (${selectedCount.value})`,
          icon: Copy,
          disabled: Boolean(props.bulkBusy),
        } satisfies MenuActionItem,
      ]
    : []),
  ...((props.selectedActiveCount ?? 0) > 0
    ? [
        {
          key: 'archive',
          label: `Archivieren (${props.selectedActiveCount ?? 0})`,
          icon: Archive,
          disabled: Boolean(props.bulkBusy || !props.canBulkArchive),
          separatorBefore: true,
        } satisfies MenuActionItem,
      ]
    : []),
  ...((props.selectedArchivedCount ?? 0) > 0
    ? [
        {
          key: 'restore',
          label: `Wiederherstellen (${props.selectedArchivedCount ?? 0})`,
          icon: Archive,
          disabled: Boolean(props.bulkBusy || !props.canBulkRestore),
        } satisfies MenuActionItem,
      ]
    : []),
  ...(selectedCount.value > 0
    ? [
        {
          key: 'delete',
          label: `Endgültig löschen (${selectedCount.value > 10 ? 'max. 10' : selectedCount.value})`,
          icon: Trash2,
          destructive: true,
          disabled: Boolean(props.bulkBusy || selectedCount.value > 10),
          separatorBefore: true,
        } satisfies MenuActionItem,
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
        <span
          class="rounded-full bg-card/80 px-3 py-1.5 text-xs font-semibold tabular-nums text-muted-foreground ring-1 ring-hairline/80"
          aria-live="polite"
        >
          {{ filtered.length }} von {{ total }} geladenen Kursen
        </span>
        <Button
          v-if="canPlan && !failure"
          :variant="selectionMode ? 'brand' : 'outline'"
          size="sm"
          shape="pill"
          class="shrink-0"
          :disabled="bulkBusy"
          :aria-pressed="selectionMode"
          @click="emit('toggleSelectionMode')"
        >
          <CheckSquare aria-hidden="true" />
          Mehrfachauswahl
        </Button>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          class="shrink-0"
          :disabled="!filtered.length"
          @click="exportCoursesCsv(false)"
        >
          <Download aria-hidden="true" />
          CSV-Export
        </Button>
        <Button
          size="icon"
          variant="tinted"
          shape="pill"
          class="shrink-0"
          aria-label="Kurse aktualisieren"
          :disabled="loading"
          @click="emit('refresh')"
        >
          <RefreshCw aria-hidden="true" />
        </Button>
      </template>
    </PageHeader>
    <slot name="removal" />
    <Alert v-if="bulkNotice" :tone="bulkNotice.tone" role="status">{{ bulkNotice.message }}</Alert>
    <Card accent="blue" class="grid gap-3 rounded-2xl p-4">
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
        <Button
          v-if="canFilterMine"
          :variant="mine ? 'brand' : 'outline'"
          size="sm"
          shape="pill"
          class="shrink-0"
          :aria-pressed="mine"
          @click="mine = !mine"
        >
          Meine Kurse
        </Button>
        <Popover v-model:open="filterOpen" align="end" class="w-80 sm:w-96">
          <template #trigger>
            <Button
              type="button"
              :variant="popoverFilterCount > 0 ? 'tinted' : 'outline'"
              size="sm"
              shape="pill"
              class="shrink-0 gap-1.5"
              :aria-expanded="filterOpen"
            >
              <SlidersHorizontal class="size-4" aria-hidden="true" />
              Filter &amp; Sortierung
              <Badge
                v-if="popoverFilterCount > 0"
                variant="info"
                class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
              >
                {{ popoverFilterCount }}
              </Badge>
            </Button>
          </template>
          <div class="grid gap-3">
            <div class="flex items-center justify-between">
              <p class="text-sm font-semibold">Filter &amp; Sortierung</p>
              <Button
                v-if="popoverFilterCount > 0"
                type="button"
                variant="ghost"
                size="sm"
                class="h-auto px-2 py-1 text-xs"
                @click="resetFilters"
              >
                Zurücksetzen
              </Button>
            </div>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Dozent
              <Select v-model="lecturer" aria-label="Dozent">
                <option value="all">Alle Dozenten</option>
                <option v-for="name in lecturers" :key="name" :value="name">{{ name }}</option>
              </Select>
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Unternehmen
              <Select v-model="company" aria-label="Unternehmen">
                <option value="all">Alle Unternehmen</option>
                <option v-for="name in companies" :key="name" :value="name">{{ name }}</option>
              </Select>
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Phase
              <Select v-model="phase" aria-label="Phase">
                <option value="all">Alle Phasen</option>
                <option v-for="(label, key) in phaseFilters" :key="key" :value="key">{{ label }}</option>
              </Select>
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Angebotsstatus
              <Select v-model="offer" aria-label="Angebotsstatus">
                <option value="all">Alle Angebotsstatus</option>
                <option v-for="(label, key) in offerFilters" :key="key" :value="key">{{ label }}</option>
              </Select>
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Kursstatus
              <Select v-model="status" aria-label="Kursstatus">
                <option value="all">Alle Status</option>
                <option value="published">Veröffentlicht</option>
                <option value="draft">Entwurf</option>
                <option value="archived">Archiviert</option>
              </Select>
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Sortierung
              <Select :model-value="sort" aria-label="Kurse sortieren" @update:model-value="updateSort">
                <option value="date">Startdatum (nächste zuerst)</option>
                <option value="title">Titel (A–Z)</option>
                <option value="company">Unternehmen (A–Z)</option>
                <option value="status">Status</option>
              </Select>
            </label>
            <div class="grid gap-2 border-t border-hairline/70 pt-3">
              <p class="flex items-center gap-1.5 text-xs font-semibold text-muted-foreground">
                <Bookmark class="size-3.5" aria-hidden="true" />
                Gespeicherte Ansichten
              </p>
              <form class="flex items-center gap-1.5" @submit.prevent="submitPreset">
                <Input
                  v-model="presetName"
                  placeholder="Name der Ansicht"
                  maxlength="80"
                  aria-label="Filteransicht benennen"
                  class="h-8 min-w-0 flex-1 text-xs"
                />
                <Button type="submit" size="sm" variant="outline" shape="pill" :disabled="!presetName.trim()">
                  Speichern
                </Button>
              </form>
              <div v-if="presets?.length" class="flex flex-wrap gap-1.5">
                <div
                  v-for="preset in presets"
                  :key="preset.id"
                  class="inline-flex items-center gap-0.5 rounded-full border border-hairline bg-surface-muted/40 pl-2 pr-1 py-0.5"
                >
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    shape="pill"
                    class="h-6 px-1.5 text-xs"
                    @click="emit('applyPreset', preset.id)"
                  >
                    {{ preset.name }}
                  </Button>
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    shape="pill"
                    class="size-5"
                    :aria-label="preset.name + ' löschen'"
                    @click="emit('deletePreset', preset.id)"
                  >
                    <X class="size-3" aria-hidden="true" />
                  </Button>
                </div>
              </div>
            </div>
          </div>
        </Popover>
      </div>
      <div v-if="$slots.export" class="min-w-0">
        <slot name="export" />
      </div>
      <div
        v-if="!failure"
        class="flex flex-wrap items-center gap-2 border-t border-hairline/70 pt-3"
        aria-label="Kurs-Kennzahlen"
      >
        <Badge variant="info" class="tabular-nums">Veröffentlicht: {{ kpis.published }}</Badge>
        <Badge variant="success" class="tabular-nums">Besetzt: {{ kpis.filled }}</Badge>
        <Badge variant="secondary" class="tabular-nums">Entwürfe: {{ kpis.drafts }}</Badge>
      </div>
      <div
        v-if="activeFilters.length"
        role="group"
        aria-label="Aktive Filter"
        class="flex flex-wrap items-center gap-2"
      >
        <Button
          v-for="chip in activeFilters"
          :key="chip.key"
          variant="secondary"
          size="sm"
          shape="pill"
          class="min-h-8 gap-1.5 px-3 text-xs"
          :aria-label="chip.label + ' entfernen'"
          @click="chip.clear()"
        >
          <span>{{ chip.label }}</span>
          <X class="size-3.5" aria-hidden="true" />
        </Button>
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          class="min-h-8 text-xs text-muted-foreground hover:text-foreground"
          @click="resetFilters"
        >
          Alle zurücksetzen
        </Button>
      </div>
    </Card>
    <div
      v-if="showBulkBar"
      role="region"
      aria-label="Mehrfachauswahl-Aktionen"
      class="sticky bottom-4 z-40 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-primary/35 bg-card/95 px-4 py-3 shadow-md backdrop-blur-sm"
    >
      <div class="grid gap-0.5">
        <span class="text-sm font-semibold tabular-nums">
          {{ selectedCount }} {{ selectedCount === 1 ? 'Kurs' : 'Kurse' }} ausgewählt
        </span>
        <span v-if="selectedCount > 10" class="text-xs text-muted-foreground">
          Endgültiges Löschen ist auf maximal 10 Kurse pro Vorgang begrenzt.
        </span>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="bulkBusy || !filtered.length"
          @click="emit('selectAllVisible')"
        >
          Alle auswählen
        </Button>
        <DropdownMenu
          v-if="bulkMenuItems.length"
          :items="bulkMenuItems"
          label="Aktionen"
          @select="handleBulkMenu"
        >
          <template #trigger>
            <Button variant="outline" size="sm" shape="pill" class="sm:hidden" :disabled="bulkBusy">
              <MoreHorizontal aria-hidden="true" />
              Aktionen
            </Button>
          </template>
        </DropdownMenu>
        <Button
          v-if="selectedCount > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden"
          :disabled="bulkBusy"
          @click="exportCoursesCsv(true)"
        >
          <Download aria-hidden="true" />
          Auswahl CSV ({{ selectedCount }})
        </Button>
        <Button
          v-if="selectedCount > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden"
          :disabled="bulkBusy"
          @click="emit('requestBulkJsonExport')"
        >
          <FileJson aria-hidden="true" />
          Auswahl JSON ({{ selectedCount }})
        </Button>
        <Button
          v-if="(selectedPublishableCount ?? 0) > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden"
          :disabled="bulkBusy"
          @click="emit('requestBulkPublish', true)"
        >
          <Eye aria-hidden="true" />
          Veröffentlichen ({{ selectedPublishableCount ?? 0 }})
        </Button>
        <Button
          v-if="(selectedUnpublishableCount ?? 0) > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden"
          :disabled="bulkBusy"
          @click="emit('requestBulkPublish', false)"
        >
          <EyeOff aria-hidden="true" />
          Auf Entwurf ({{ selectedUnpublishableCount ?? 0 }})
        </Button>
        <Button
          v-if="selectedCount > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden"
          :disabled="bulkBusy"
          @click="emit('requestBulkDuplicate')"
        >
          <Copy aria-hidden="true" />
          Duplizieren ({{ selectedCount }})
        </Button>
        <Button
          v-if="(selectedActiveCount ?? 0) > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden"
          :disabled="bulkBusy || !canBulkArchive"
          @click="emit('requestBulkArchive', 'archive')"
        >
          <Archive aria-hidden="true" />
          Archivieren ({{ selectedActiveCount ?? 0 }})
        </Button>
        <Button
          v-if="(selectedArchivedCount ?? 0) > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden"
          :disabled="bulkBusy || !canBulkRestore"
          @click="emit('requestBulkArchive', 'restore')"
        >
          <Archive aria-hidden="true" />
          Wiederherstellen ({{ selectedArchivedCount ?? 0 }})
        </Button>
        <Button
          v-if="selectedCount > 0"
          variant="outline"
          size="sm"
          shape="pill"
          class="max-sm:hidden text-danger hover:border-danger/60 hover:bg-danger/10"
          :disabled="bulkBusy || selectedCount > 10"
          :title="selectedCount > 10 ? 'Maximal 10 Kurse gleichzeitig endgültig löschen' : undefined"
          @click="emit('requestBulkDeletePreview')"
        >
          <Trash2 aria-hidden="true" />
          Endgültig löschen ({{ selectedCount > 10 ? 'max. 10' : selectedCount }})
        </Button>
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          :disabled="bulkBusy || selectedCount === 0"
          @click="emit('clearSelection')"
        >
          Auswahl aufheben
        </Button>
      </div>
    </div>
    <div v-if="filtered.length" class="grid gap-5">
      <section
        v-for="group in groupedSections"
        :key="group.key"
        class="grid min-w-0 gap-3"
        :aria-label="group.label"
      >
        <Button
          type="button"
          variant="ghost"
          class="flex h-auto items-center justify-between gap-2 rounded-xl border border-hairline/70 bg-card/60 px-4 py-2.5 text-left hover:bg-surface-muted/40"
          :aria-expanded="!collapsed[group.key]"
          @click="toggleSection(group.key)"
        >
          <span class="flex items-center gap-2.5">
            <span class="font-display text-sm font-bold tracking-tight text-foreground">{{
              group.label
            }}</span>
            <Badge variant="secondary" class="tabular-nums">{{ group.entries.length }}</Badge>
          </span>
          <ChevronDown
            class="size-4 shrink-0 text-muted-foreground transition-transform duration-150"
            :class="collapsed[group.key] ? '-rotate-90' : ''"
            aria-hidden="true"
          />
        </Button>
        <ul
          v-if="!collapsed[group.key] && group.entries.length"
          class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4"
        >
          <li v-for="entry in group.entries" :key="entry.row.id" class="flex min-w-0 flex-col">
            <CourseRow
              :entry="entry"
              :active="entry.row.id === selected"
              :selectable="canPlan && !failure"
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
        <p
          v-else-if="!collapsed[group.key]"
          class="rounded-xl border border-dashed border-hairline px-4 py-3 text-xs text-muted-foreground"
        >
          Keine Kurse in diesem Bereich.
        </p>
      </section>
    </div>
    <AsyncState v-if="failure" :state="failure" @retry="emit('retry')" />
    <AsyncState v-else-if="loading" state="loading" />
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
