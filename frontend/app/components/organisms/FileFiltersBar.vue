<script setup lang="ts">
import { RotateCcw } from 'lucide-vue-next'
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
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

defineEmits<{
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

const hasActiveFilters = computed(
  () =>
    !!(
      search.value.trim() ||
      kind.value ||
      scopeFilter.value ||
      statusFilter.value ||
      folder.value.trim() ||
      tag.value.trim() ||
      mine.value ||
      sort.value !== 'date_desc'
    ),
)
</script>

<template>
  <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-4">
    <div class="grid min-w-0 gap-2 sm:grid-cols-2 lg:grid-cols-3">
      <SearchField v-model="search" label="Dateien suchen" placeholder="Dateien suchen" maxlength="160" />
      <Select v-model="kind" aria-label="Kategorie">
        <option value="">Alle Kategorien</option>
        <option v-for="(label, id) in kinds" :key="id" :value="id">{{ label }}</option>
      </Select>
      <Select v-model="scopeFilter" aria-label="Bereich">
        <option value="">Alle Bereiche</option>
        <option v-for="(label, id) in scopes" :key="id" :value="id">{{ label }}</option>
      </Select>
      <Select v-model="statusFilter" aria-label="Prüfstatus">
        <option value="">Alle Status</option>
        <option v-for="(label, id) in statuses" :key="id" :value="id">{{ label }}</option>
      </Select>
      <Select v-model="sort" aria-label="Sortierung">
        <option value="date_desc">Datum: Neueste zuerst</option>
        <option value="date_asc">Datum: Älteste zuerst</option>
        <option value="name_asc">Name: A–Z</option>
        <option value="name_desc">Name: Z–A</option>
        <option value="size_desc">Größe: Größte zuerst</option>
        <option value="size_asc">Größe: Kleinste zuerst</option>
      </Select>
      <Input v-model="folder" aria-label="Ordner" placeholder="Ordner" maxlength="80" />
      <Input v-model="tag" aria-label="Tag" placeholder="Tag" maxlength="60" />
    </div>
    <div
      v-if="folderSuggestions?.length || tagSuggestions?.length"
      class="flex flex-wrap items-center gap-1.5"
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
    <div class="flex flex-wrap items-center gap-2">
      <Button
        :variant="mine ? 'secondary' : 'outline'"
        shape="pill"
        :aria-pressed="mine"
        @click="mine = !mine"
        >Nur eigene Dateien</Button
      >
      <Button
        v-if="hasActiveFilters"
        variant="ghost"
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
