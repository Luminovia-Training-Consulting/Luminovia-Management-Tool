<script setup lang="ts">
import { computed } from 'vue'
import { Archive, CheckSquare, Download, RefreshCw, Trash2, X } from 'lucide-vue-next'
import {
  courseOfferBadge,
  courseStatus,
  courseTime,
  offerFilters,
  phaseFilters,
  type CourseEntry,
  type CourseFailure,
  type CourseSortKey,
} from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'

const props = defineProps<{
  total: number
  filtered: CourseEntry[]
  selected: string
  loading: boolean
  more: boolean
  failure?: CourseFailure
  canPlan: boolean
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
}>()

const search = defineModel<string>('search', { required: true })
const status = defineModel<string>('status', { required: true })
const offer = defineModel<string>('offer', { required: true })
const lecturer = defineModel<string>('lecturer', { required: true })
const company = defineModel<string>('company', { required: true })
const phase = defineModel<string>('phase', { required: true })
const sort = defineModel<CourseSortKey>('sort', { default: 'date' })
const mine = defineModel<boolean>('mine', { required: true })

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

function exportCoursesCsv() {
  const now = Date.now()
  const rows = props.filtered.map((entry) => {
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
    'luminovia-kurse.csv',
    ['Titel', 'Unternehmen', 'Dozenten', 'Status', 'Angebotsstatus', 'Start', 'Ende', 'Ort'],
    rows,
  )
}

function updateSort(value: string | undefined) {
  if (value === 'date' || value === 'title' || value === 'company' || value === 'status') {
    sort.value = value
  }
}

const emit = defineEmits<{
  refresh: []
  select: [id: string]
  retry: []
  loadMore: []
  clearTemplate: []
  toggleSelectionMode: []
  toggleSelect: [id: string]
  selectAllVisible: []
  clearSelection: []
  requestBulkArchive: [mode: 'archive' | 'restore']
  requestBulkDeletePreview: []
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
          @click="exportCoursesCsv"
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
    <div
      v-if="selectionMode && !failure"
      role="region"
      aria-label="Mehrfachauswahl-Aktionen"
      class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-primary/30 bg-card px-4 py-3 shadow-xs"
    >
      <span class="text-sm font-semibold tabular-nums">
        {{ selectedCount }} {{ selectedCount === 1 ? 'Kurs' : 'Kurse' }} ausgewählt
      </span>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="bulkBusy || !filtered.length"
          @click="emit('selectAllVisible')"
        >
          Alle sichtbaren auswählen
        </Button>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="bulkBusy || !canBulkArchive"
          @click="emit('requestBulkArchive', 'archive')"
        >
          <Archive aria-hidden="true" />
          Archivieren ({{ selectedActiveCount ?? 0 }})
        </Button>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="bulkBusy || !canBulkRestore"
          @click="emit('requestBulkArchive', 'restore')"
        >
          <Archive aria-hidden="true" />
          Wiederherstellen ({{ selectedArchivedCount ?? 0 }})
        </Button>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          class="text-danger hover:border-danger/60 hover:bg-danger/10"
          :disabled="bulkBusy || selectedCount === 0 || selectedCount > 10"
          @click="emit('requestBulkDeletePreview')"
        >
          <Trash2 aria-hidden="true" />
          Löschvorschau ({{ selectedCount }})
        </Button>
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          :disabled="bulkBusy || selectedCount === 0"
          @click="emit('clearSelection')"
        >
          Auswahl leeren
        </Button>
      </div>
    </div>
    <Card accent="blue" class="grid gap-3 rounded-2xl p-4">
      <div v-if="canPlan || $slots.export" class="flex flex-wrap items-center gap-2">
        <slot v-if="canPlan" name="actions" />
        <slot name="export" />
      </div>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <SearchField
          v-model="search"
          class="sm:col-span-2 xl:col-span-4"
          label="Geladene Kurse durchsuchen"
          placeholder="Kurs, Firma, Dozent, Ort oder Auftrag suchen"
        />
        <Select v-model="lecturer" aria-label="Dozent">
          <option value="all">Alle Dozenten</option>
          <option v-for="name in lecturers" :key="name" :value="name">{{ name }}</option>
        </Select>
        <Select v-model="company" aria-label="Unternehmen">
          <option value="all">Alle Unternehmen</option>
          <option v-for="name in companies" :key="name" :value="name">{{ name }}</option>
        </Select>
        <Select v-model="phase" aria-label="Phase">
          <option value="all">Alle Phasen</option>
          <option v-for="(label, key) in phaseFilters" :key="key" :value="key">{{ label }}</option>
        </Select>
        <Select v-model="offer" aria-label="Angebotsstatus">
          <option value="all">Alle Angebotsstatus</option>
          <option v-for="(label, key) in offerFilters" :key="key" :value="key">{{ label }}</option>
        </Select>
        <Select v-model="status" aria-label="Kursstatus">
          <option value="all">Alle Status</option>
          <option value="published">Veröffentlicht</option>
          <option value="draft">Entwurf</option>
          <option value="archived">Archiviert</option>
        </Select>
        <Select :model-value="sort" aria-label="Kurse sortieren" @update:model-value="updateSort">
          <option value="date">Sortierung: Standard</option>
          <option value="title">Titel (A–Z)</option>
          <option value="company">Unternehmen (A–Z)</option>
          <option value="status">Status</option>
        </Select>
        <Button
          v-if="canFilterMine"
          :variant="mine ? 'brand' : 'outline'"
          shape="pill"
          class="justify-self-start"
          :aria-pressed="mine"
          @click="mine = !mine"
        >
          Meine Kurse
        </Button>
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
    <ul v-if="filtered.length" class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4">
      <li v-for="entry in filtered" :key="entry.row.id" class="flex min-w-0 flex-col gap-2">
        <div v-if="selectionMode" class="flex items-center px-1">
          <Checkbox
            :model-value="!!selectedIds?.has(entry.row.id)"
            :disabled="bulkBusy"
            :aria-label="entry.title + ' auswählen'"
            @update:model-value="emit('toggleSelect', entry.row.id)"
          >
            Auswählen
          </Checkbox>
        </div>
        <CourseRow
          :entry="entry"
          :active="entry.row.id === selected"
          @select="selectionMode ? emit('toggleSelect', $event) : emit('select', $event)"
        />
      </li>
    </ul>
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
