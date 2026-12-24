<script setup lang="ts">
import { RotateCcw, SlidersHorizontal } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { kinds, scopes, statuses } from '~/lib/files'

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
  <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-4">
    <div class="grid min-w-0 gap-2 sm:grid-cols-[minmax(0,1fr)_14rem_auto]">
      <SearchField v-model="search" label="Dateien suchen" placeholder="Dateien suchen" maxlength="160" />
      <Select v-model="sort" aria-label="Sortierung">
        <option value="date_desc">Datum: Neueste zuerst</option>
        <option value="date_asc">Datum: Älteste zuerst</option>
        <option value="name_asc">Name: A–Z</option>
        <option value="name_desc">Name: Z–A</option>
        <option value="size_desc">Größe: Größte zuerst</option>
        <option value="size_asc">Größe: Kleinste zuerst</option>
      </Select>
      <Button
        type="button"
        shape="pill"
        :variant="showMoreFilters || secondaryFilterCount > 0 ? 'tinted' : 'outline'"
        :aria-expanded="showMoreFilters"
        @click="showMoreFilters = !showMoreFilters"
      >
        <SlidersHorizontal aria-hidden="true" />
        Weitere Filter
        <Badge v-if="secondaryFilterCount > 0" variant="info" class="tabular-nums">
          {{ secondaryFilterCount }}
        </Badge>
      </Button>
    </div>
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Kategorien filtern">
      <Button
        type="button"
        size="sm"
        shape="pill"
        :variant="kind === '' ? 'default' : 'outline'"
        :aria-pressed="kind === ''"
        @click="kind = ''"
      >
        Alle
      </Button>
      <Button
        v-for="(label, id) in kinds"
        :key="id"
        type="button"
        size="sm"
        shape="pill"
        :variant="kind === id ? 'default' : 'outline'"
        :aria-pressed="kind === id"
        @click="kind = kind === id ? '' : id"
      >
        {{ label }}
      </Button>
    </div>
    <div
      v-if="showMoreFilters"
      class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3"
    >
      <div class="grid min-w-0 gap-2 sm:grid-cols-2 lg:grid-cols-4">
        <Select v-model="scopeFilter" aria-label="Bereich">
          <option value="">Alle Bereiche</option>
          <option v-for="(label, id) in scopes" :key="id" :value="id">{{ label }}</option>
        </Select>
        <Select v-model="statusFilter" aria-label="Prüfstatus">
          <option value="">Alle Status</option>
          <option v-for="(label, id) in statuses" :key="id" :value="id">{{ label }}</option>
        </Select>
        <Input v-model="folder" aria-label="Ordner" placeholder="Ordner" maxlength="80" />
        <Input v-model="tag" aria-label="Tag" placeholder="Tag" maxlength="60" />
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <Button
          size="sm"
          :variant="mine ? 'secondary' : 'outline'"
          shape="pill"
          :aria-pressed="mine"
          @click="mine = !mine"
          >Nur eigene Dateien</Button
        >
        <Button
          v-for="item in folderSuggestions"
          :key="'f-' + item"
          type="button"
          size="sm"
          shape="pill"
          :variant="folder === item ? 'secondary' : 'ghost'"
          @click="folder = folder === item ? '' : item"
        >
          Ordner: {{ item }}
        </Button>
        <Button
          v-for="item in tagSuggestions"
          :key="'t-' + item"
          type="button"
          size="sm"
          shape="pill"
          :variant="tag === item ? 'secondary' : 'ghost'"
          @click="tag = tag === item ? '' : item"
        >
          #{{ item }}
        </Button>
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
      <Button
        v-if="hasActiveFilters"
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="batchActive"
        @click="$emit('reset-filters')"
        ><RotateCcw aria-hidden="true" />Filter zurücksetzen</Button
      >
      <Button v-if="!selecting && hasRows" variant="outline" shape="pill" @click="$emit('start-select')"
        >Mehrere auswählen</Button
      >
      <Button
        v-if="!selecting && hasRows"
        variant="outline"
        shape="pill"
        :disabled="batchActive"
        @click="$emit('export-csv')"
        >CSV-Export</Button
      >
      <Button
        v-if="!selecting && hasRows"
        variant="outline"
        shape="pill"
        :disabled="batchActive"
        @click="$emit('export-json')"
        >JSON-Export</Button
      >
      <template v-if="selecting">
        <Badge v-if="selectedCount && selectedSizeLabel" variant="neutral" class="tabular-nums">
          {{ selectedCount }} ausgewählt · {{ selectedSizeLabel }}
        </Badge>
        <Button variant="outline" shape="pill" :disabled="batchActive" @click="$emit('select-all')"
          >Geladene auswählen</Button
        >
        <Button
          v-if="selectedCount"
          variant="ghost"
          shape="pill"
          :disabled="batchActive"
          @click="$emit('clear-selection')"
          >Auswahl leeren</Button
        >
        <Button shape="pill" :disabled="!zipEligibleCount || batchActive" @click="$emit('zip')">{{
          batchActive && batchKind === 'zip'
            ? `ZIP ${batchCount} / ${batchTotal}`
            : 'ZIP laden (' + zipEligibleCount + ')'
        }}</Button>
        <Button
          variant="outline"
          shape="pill"
          :disabled="!canLabelSelected || batchActive"
          @click="$emit('label-selected')"
          >{{
            batchActive && batchKind === 'labels'
              ? `Speichern ${batchCount} / ${batchTotal}`
              : 'Ordner / Tags'
          }}</Button
        >
        <Button
          variant="outline"
          shape="pill"
          :disabled="!canArchiveSelected || batchActive"
          @click="$emit('archive-selected')"
          >{{
            batchActive && batchKind === 'archive'
              ? `Archivieren ${batchCount} / ${batchTotal}`
              : 'Archivieren'
          }}</Button
        >
        <Button
          variant="outline"
          shape="pill"
          :disabled="!selectedCount || batchActive"
          @click="$emit('export-csv')"
          >CSV-Export</Button
        >
        <Button
          variant="outline"
          shape="pill"
          :disabled="!selectedCount || batchActive"
          @click="$emit('export-json')"
          >JSON-Export</Button
        >
        <Button
          v-if="canDeleteDocs"
          variant="destructive"
          shape="pill"
          :disabled="!selectedCount || batchActive"
          @click="$emit('delete-selected')"
          >Endgültig löschen</Button
        >
        <Button variant="outline" shape="pill" @click="$emit('cancel-select')">Abbrechen</Button>
      </template>
    </div>
  </Card>
</template>
