<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { kinds } from '~/lib/files'

export type FileBatchKind = 'zip' | 'archive' | 'labels' | 'soft-delete'

defineProps<{
  hasRows: boolean
  selecting: boolean
  selectedCount: number
  zipEligibleCount: number
  canArchiveSelected: boolean
  canLabelSelected: boolean
  canDeleteDocs: boolean
  batchActive: boolean
  batchKind?: FileBatchKind
  batchCount: number
  batchTotal: number
}>()

const search = defineModel<string>('search', { required: true })
const kind = defineModel<string>('kind', { required: true })
const folder = defineModel<string>('folder', { required: true })
const tag = defineModel<string>('tag', { required: true })
const mine = defineModel<boolean>('mine', { required: true })

defineEmits<{
  'start-select': []
  'select-all': []
  'clear-selection': []
  zip: []
  'label-selected': []
  'archive-selected': []
  'soft-delete-selected': []
  'delete-selected': []
  'export-csv': []
  'cancel-select': []
}>()
</script>

<template>
  <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-4">
    <div class="grid min-w-0 gap-2 sm:grid-cols-2">
      <SearchField v-model="search" label="Dateien suchen" placeholder="Dateien suchen" maxlength="160" />
      <Select v-model="kind" aria-label="Kategorie">
        <option value="">Alle Kategorien</option>
        <option v-for="(label, id) in kinds" :key="id" :value="id">{{ label }}</option>
      </Select>
      <Input v-model="folder" aria-label="Ordner" placeholder="Ordner" maxlength="80" />
      <Input v-model="tag" aria-label="Tag" placeholder="Tag" maxlength="60" />
    </div>
    <div class="flex flex-wrap gap-2">
      <Button
        :variant="mine ? 'secondary' : 'outline'"
        shape="pill"
        :aria-pressed="mine"
        @click="mine = !mine"
        >Nur eigene Dateien</Button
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
      <template v-if="selecting">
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
          :disabled="!canArchiveSelected || batchActive"
          @click="$emit('soft-delete-selected')"
          >{{
            batchActive && batchKind === 'soft-delete' ? `Löschen ${batchCount} / ${batchTotal}` : 'Löschen'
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
