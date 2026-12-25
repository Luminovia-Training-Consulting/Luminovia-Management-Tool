<script setup lang="ts">
import { ref } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips from '~/components/molecules/ActiveFilterChips.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import CourseDirectoryFilterPopover from '~/components/molecules/CourseDirectoryFilterPopover.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import { bulkNoticeColor, useCourseDirectoryCard } from '~/composables/courses/useCourseDirectoryCard'
import type { CourseEntry, CourseFailure, CourseLifecycleSection, CourseSortKey } from '~/lib/course-library'
import type { FilterPreset } from '~/lib/saved-presets'
import { portalCardClass } from '~/lib/tones'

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

const collapsed = ref<Record<CourseLifecycleSection, boolean>>({
  draft: false,
  open: false,
  filled: false,
  past: false,
})

function toggleSection(key: CourseLifecycleSection) {
  collapsed.value = { ...collapsed.value, [key]: !collapsed.value[key] }
}

const {
  selectedCount,
  showBulkBar,
  groupedSections,
  kpis,
  activeFilters,
  resetFilters,
  exportCoursesCsv,
  bulkMenuItems,
} = useCourseDirectoryCard(props, { search, status, offer, lecturer, company, phase, sort, mine }, () =>
  emit('clearTemplate'),
)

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
        <CourseDirectoryFilterPopover
          v-model:status="status"
          v-model:offer="offer"
          v-model:lecturer="lecturer"
          v-model:company="company"
          v-model:phase="phase"
          v-model:sort="sort"
          :lecturers="lecturers"
          :companies="companies"
          :presets="presets"
          @reset="resetFilters"
          @save-preset="emit('savePreset', $event)"
          @apply-preset="emit('applyPreset', $event)"
          @delete-preset="emit('deletePreset', $event)"
        />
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
