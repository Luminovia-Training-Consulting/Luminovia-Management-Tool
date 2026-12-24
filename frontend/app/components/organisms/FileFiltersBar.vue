<script setup lang="ts">
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import { kinds, scopes, statuses } from '~/lib/files'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

export type FileBatchKind = 'zip' | 'archive' | 'labels'
export type FileSortOrder = 'date_desc' | 'date_asc' | 'name_asc' | 'name_desc' | 'size_desc' | 'size_asc'

defineProps<{
  hasRows: boolean
  selecting: boolean
  selectedCount: number
  selectedSizeLabel?: string
  zipEligibleCount: number
  canArchiveSelected: boolean
  canLabelSelected: boolean
  canDeleteDocs: boolean
  batchActive: boolean
  batchKind?: FileBatchKind
  batchCount: number
  batchTotal: number
  folderSuggestions?: string[]
  tagSuggestions?: string[]
}>()

const search = defineModel<string>('search', { required: true })
const kind = defineModel<string>('kind', { required: true })
const scopeFilter = defineModel<string>('scopeFilter', { default: '' })
const statusFilter = defineModel<string>('statusFilter', { default: '' })
const folder = defineModel<string>('folder', { required: true })
const tag = defineModel<string>('tag', { required: true })
const mine = defineModel<boolean>('mine', { required: true })
const sort = defineModel<FileSortOrder>('sort', { default: 'date_desc' })

const emit = defineEmits<{
  'start-select': []
  'select-all': []
  'clear-selection': []
  zip: []
  'label-selected': []
  'archive-selected': []
  'delete-selected': []
  'export-csv': []
  'export-json': []
  'cancel-select': []
  'reset-filters': []
}>()

const sortItems: PortalSelectItem[] = [
  selectItem('Datum: Neueste zuerst', 'date_desc'),
  selectItem('Datum: Älteste zuerst', 'date_asc'),
  selectItem('Name: A–Z', 'name_asc'),
  selectItem('Name: Z–A', 'name_desc'),
  selectItem('Größe: Größte zuerst', 'size_desc'),
  selectItem('Größe: Kleinste zuerst', 'size_asc'),
]

const scopeItems: PortalSelectItem[] = [
  selectItem('Alle Bereiche', ''),
  ...Object.entries(scopes).map(([id, label]) => selectItem(label, id)),
]

const statusItems: PortalSelectItem[] = [
  selectItem('Alle Status', ''),
  ...Object.entries(statuses).map(([id, label]) => selectItem(label, id)),
]

function onSortChange(raw: unknown) {
  const value = fromSelectValue(raw)
  if (
    value === 'date_desc' ||
    value === 'date_asc' ||
    value === 'name_asc' ||
    value === 'name_desc' ||
    value === 'size_desc' ||
    value === 'size_asc'
  ) {
    sort.value = value
  }
}

const showMoreFilters = ref(false)
const secondaryFilterCount = computed(() => {
  let total = 0
  if (scopeFilter.value) total++
  if (statusFilter.value) total++
  if (folder.value.trim()) total++
  if (tag.value.trim()) total++
  if (mine.value) total++
  return total
})

const chips = computed<ActiveFilterChip[]>(() => {
  const list: ActiveFilterChip[] = []
  if (search.value.trim()) list.push({ key: 'search', label: `Suche: ${search.value.trim()}` })
  if (kind.value)
    list.push({ key: 'kind', label: `Kategorie: ${kinds[kind.value as keyof typeof kinds] ?? kind.value}` })
  if (scopeFilter.value) {
    list.push({
      key: 'scope',
      label: `Bereich: ${scopes[scopeFilter.value as keyof typeof scopes] ?? scopeFilter.value}`,
    })
  }
  if (statusFilter.value) {
    list.push({ key: 'status', label: `Status: ${statuses[statusFilter.value] ?? statusFilter.value}` })
  }
  if (folder.value.trim()) list.push({ key: 'folder', label: `Ordner: ${folder.value.trim()}` })
  if (tag.value.trim()) list.push({ key: 'tag', label: `#${tag.value.trim()}` })
  if (mine.value) list.push({ key: 'mine', label: 'Nur eigene Dateien' })
  if (sort.value !== 'date_desc') list.push({ key: 'sort', label: 'Benutzerdefinierte Sortierung' })
  return list
})

function removeChip(key: string) {
  if (key === 'search') search.value = ''
  else if (key === 'kind') kind.value = ''
  else if (key === 'scope') scopeFilter.value = ''
  else if (key === 'status') statusFilter.value = ''
  else if (key === 'folder') folder.value = ''
  else if (key === 'tag') tag.value = ''
  else if (key === 'mine') mine.value = false
  else if (key === 'sort') sort.value = 'date_desc'
}

const hasActiveFilters = computed(() => chips.value.length > 0)
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid min-w-0 gap-3 p-4' }">
    <div class="grid min-w-0 gap-2 sm:grid-cols-[minmax(0,1fr)_14rem_auto]">
      <SearchField v-model="search" label="Dateien suchen" placeholder="Dateien suchen" maxlength="160" />
      <USelect
        :model-value="sort"
        :items="sortItems"
        value-key="value"
        label-key="label"
        aria-label="Sortierung"
        class="w-full"
        @update:model-value="onSortChange"
      />
      <UButton
        type="button"
        icon="i-lucide-sliders-horizontal"
        class="rounded-full"
        :color="showMoreFilters || secondaryFilterCount > 0 ? 'primary' : 'neutral'"
        :variant="showMoreFilters || secondaryFilterCount > 0 ? 'soft' : 'outline'"
        :aria-expanded="showMoreFilters"
        @click="showMoreFilters = !showMoreFilters"
      >
        Weitere Filter
        <UBadge v-if="secondaryFilterCount > 0" color="info" variant="subtle" class="tabular-nums">
          {{ secondaryFilterCount }}
        </UBadge>
      </UButton>
    </div>
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Kategorien filtern">
      <UButton
        type="button"
        size="sm"
        class="rounded-full"
        :color="kind === '' ? 'primary' : 'neutral'"
        :variant="kind === '' ? 'solid' : 'outline'"
        :aria-pressed="kind === ''"
        @click="kind = ''"
      >
        Alle
      </UButton>
      <UButton
        v-for="(label, id) in kinds"
        :key="id"
        type="button"
        size="sm"
        class="rounded-full"
        :color="kind === id ? 'primary' : 'neutral'"
        :variant="kind === id ? 'solid' : 'outline'"
        :aria-pressed="kind === id"
        @click="kind = kind === id ? '' : id"
      >
        {{ label }}
      </UButton>
    </div>
    <div
      v-if="showMoreFilters"
      class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3"
    >
      <div class="grid min-w-0 gap-2 sm:grid-cols-2 lg:grid-cols-4">
        <USelect
          :model-value="toSelectValue(scopeFilter)"
          :items="scopeItems"
          value-key="value"
          label-key="label"
          aria-label="Bereich"
          class="w-full"
          @update:model-value="scopeFilter = fromSelectValue($event)"
        />
        <USelect
          :model-value="toSelectValue(statusFilter)"
          :items="statusItems"
          value-key="value"
          label-key="label"
          aria-label="Prüfstatus"
          class="w-full"
          @update:model-value="statusFilter = fromSelectValue($event)"
        />
        <UInput v-model="folder" aria-label="Ordner" placeholder="Ordner" maxlength="80" class="w-full" />
        <UInput v-model="tag" aria-label="Tag" placeholder="Tag" maxlength="60" class="w-full" />
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <UButton
          size="sm"
          color="neutral"
          :variant="mine ? 'soft' : 'outline'"
          class="rounded-full"
          :aria-pressed="mine"
          @click="mine = !mine"
        >
          Nur eigene Dateien
        </UButton>
        <UButton
          v-for="item in folderSuggestions"
          :key="'f-' + item"
          type="button"
          size="sm"
          color="neutral"
          class="rounded-full"
          :variant="folder === item ? 'soft' : 'ghost'"
          @click="folder = folder === item ? '' : item"
        >
          Ordner: {{ item }}
        </UButton>
        <UButton
          v-for="item in tagSuggestions"
          :key="'t-' + item"
          type="button"
          size="sm"
          color="neutral"
          class="rounded-full"
          :variant="tag === item ? 'soft' : 'ghost'"
          @click="tag = tag === item ? '' : item"
        >
          #{{ item }}
        </UButton>
      </div>
    </div>
    <ActiveFilterChips
      v-if="hasActiveFilters"
      :chips="chips"
      :disabled="batchActive"
      @remove="removeChip"
      @reset="emit('reset-filters')"
    />
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        v-if="hasActiveFilters"
        color="neutral"
        variant="ghost"
        size="sm"
        icon="i-lucide-rotate-ccw"
        class="rounded-full"
        :disabled="batchActive"
        @click="$emit('reset-filters')"
      >
        Filter zurücksetzen
      </UButton>
      <UButton
        v-if="!selecting && hasRows"
        color="neutral"
        variant="outline"
        class="rounded-full"
        @click="$emit('start-select')"
      >
        Mehrere auswählen
      </UButton>
      <UButton
        v-if="!selecting && hasRows"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="batchActive"
        @click="$emit('export-csv')"
      >
        CSV-Export
      </UButton>
      <UButton
        v-if="!selecting && hasRows"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="batchActive"
        @click="$emit('export-json')"
      >
        JSON-Export
      </UButton>
      <template v-if="selecting">
        <UBadge
          v-if="selectedCount && selectedSizeLabel"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          {{ selectedCount }} ausgewählt · {{ selectedSizeLabel }}
        </UBadge>
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="batchActive"
          @click="$emit('select-all')"
        >
          Geladene auswählen
        </UButton>
        <UButton
          v-if="selectedCount"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="batchActive"
          @click="$emit('clear-selection')"
        >
          Auswahl leeren
        </UButton>
        <UButton class="rounded-full" :disabled="!zipEligibleCount || batchActive" @click="$emit('zip')">
          {{
            batchActive && batchKind === 'zip'
              ? `ZIP ${batchCount} / ${batchTotal}`
              : 'ZIP laden (' + zipEligibleCount + ')'
          }}
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!canLabelSelected || batchActive"
          @click="$emit('label-selected')"
        >
          {{
            batchActive && batchKind === 'labels'
              ? `Speichern ${batchCount} / ${batchTotal}`
              : 'Ordner / Tags'
          }}
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!canArchiveSelected || batchActive"
          @click="$emit('archive-selected')"
        >
          {{
            batchActive && batchKind === 'archive'
              ? `Archivieren ${batchCount} / ${batchTotal}`
              : 'Archivieren'
          }}
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!selectedCount || batchActive"
          @click="$emit('export-csv')"
        >
          CSV-Export
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!selectedCount || batchActive"
          @click="$emit('export-json')"
        >
          JSON-Export
        </UButton>
        <UButton
          v-if="canDeleteDocs"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="!selectedCount || batchActive"
          @click="$emit('delete-selected')"
        >
          Endgültig löschen
        </UButton>
        <UButton color="neutral" variant="outline" class="rounded-full" @click="$emit('cancel-select')">
          Abbrechen
        </UButton>
      </template>
    </div>
  </UCard>
</template>
