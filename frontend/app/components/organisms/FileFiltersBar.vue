<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { kinds } from '~/lib/files'

defineProps<{
  hasRows: boolean
  selecting: boolean
  selectedCount: number
  batchActive: boolean
  batchCount: number
}>()

const search = defineModel<string>('search', { required: true })
const kind = defineModel<string>('kind', { required: true })
const folder = defineModel<string>('folder', { required: true })
const tag = defineModel<string>('tag', { required: true })
const mine = defineModel<boolean>('mine', { required: true })

defineEmits<{
  'start-select': []
  'select-all': []
  zip: []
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
      <template v-if="selecting">
        <Button variant="outline" shape="pill" :disabled="batchActive" @click="$emit('select-all')"
          >Geladene auswählen</Button
        >
        <Button shape="pill" :disabled="!selectedCount || batchActive" @click="$emit('zip')">{{
          batchActive ? batchCount + ' / ' + selectedCount : 'ZIP laden (' + selectedCount + ')'
        }}</Button>
        <Button variant="outline" shape="pill" @click="$emit('cancel-select')">Abbrechen</Button>
      </template>
    </div>
  </Card>
</template>
