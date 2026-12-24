<script setup lang="ts">
import { Download, FileJson } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import RecordPicker from '~/components/molecules/RecordPicker.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { actionLabels, availableResources, sectionLabels, type Target } from '~/lib/platform-transfer'
import type { PlatformAction } from '../../../shared/platform/contracts'

type Resources = ReturnType<typeof availableResources>

const props = defineProps<{
  resources: Resources
  selection: Resources[number]
  showTarget: boolean
  hits: Target[]
  more: boolean
  searched: boolean
  revision?: string
  busy: boolean
  busySearch: boolean
}>()

const kind = defineModel<string>('kind', { required: true })
const action = defineModel<PlatformAction>('action', { required: true })
const target = defineModel<string>('target', { required: true })
const keyword = defineModel<string>('keyword', { required: true })

defineEmits<{
  search: []
  next: []
  scaffold: []
  'save-schema': []
  'save-linked': []
  'save-assignment': []
}>()

const resourceSearch = ref('')
const filteredGroups = computed(() => {
  const term = resourceSearch.value.trim().toLocaleLowerCase('de')
  return Object.entries(sectionLabels)
    .map(([group, label]) => ({
      group,
      label,
      entries: props.resources.filter((entry) => {
        if (entry.section !== group) return false
        if (!term || entry.kind === kind.value) return true
        return [entry.label[0], entry.kind, label].some((val) => val.toLocaleLowerCase('de').includes(term))
      }),
    }))
    .filter((item) => item.entries.length > 0)
})
</script>

<template>
  <Card accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-4">
    <div class="grid gap-2">
      <h3 class="font-display font-semibold">Kursdateien</h3>
      <p class="text-sm text-muted-foreground">
        Für Kurse und Aufträge mit Anhängen oder mehrere JSON-Dateien aus einem ZIP.
      </p>
      <Button variant="outline" shape="pill" as-child
        ><NuxtLink to="/courses/exchange"
          ><FileJson aria-hidden="true" />Kursdaten übertragen</NuxtLink
        ></Button
      >
    </div>
    <div class="grid gap-3 border-t border-hairline pt-4">
      <h3 class="font-display font-semibold">Plattformplan erstellen</h3>
      <SearchField
        v-model="resourceSearch"
        label="Bereiche filtern"
        placeholder="Ressource suchen"
        :disabled="busy"
      />
      <Button
        v-if="resourceSearch.trim()"
        type="button"
        size="sm"
        variant="ghost"
        shape="pill"
        class="justify-self-start"
        :disabled="busy"
        @click="resourceSearch = ''"
      >
        Filter zurücksetzen
      </Button>
      <label class="grid min-w-0 gap-1 text-sm"
        >Bereich<Select v-model="kind" class="min-w-0 truncate" :disabled="busy">
          <optgroup v-for="item in filteredGroups" :key="item.group" :label="item.label">
            <option v-for="entry in item.entries" :key="entry.kind" :value="entry.kind">
              {{ entry.label[0] }}
            </option>
          </optgroup></Select
        ></label
      >
      <label class="grid min-w-0 gap-1 text-sm"
        >Aktion<Select v-model="action" :disabled="busy">
          <option v-for="choice in selection.actions" :key="choice" :value="choice">
            {{ actionLabels[choice] }}
          </option>
        </Select></label
      >
      <template v-if="showTarget">
        <RecordPicker
          v-if="selection.targetKind"
          v-model="target"
          v-model:keyword="keyword"
          label="Datensatz"
          :items="hits"
          :more="more"
          :searched="searched"
          :busy="busySearch"
          :disabled="busy"
          @search="$emit('search')"
          @next="$emit('next')"
        />
        <label class="grid min-w-0 gap-1 text-sm"
          >Datensatz-ID<Input v-model="target" :disabled="busy" class="font-mono" placeholder="UUID"
        /></label>
      </template>
      <p v-if="['update', 'archive'].includes(action) && !revision" class="text-xs text-muted-foreground">
        Lies den Datensatz zuerst, um seine aktuelle Version zu erhalten.
      </p>
      <Button :disabled="busy" variant="secondary" shape="pill" @click="$emit('scaffold')">{{
        showTarget && !target ? 'Beispiel einsetzen' : 'Plan in den Editor laden'
      }}</Button>
    </div>
    <div class="grid gap-2 border-t border-hairline pt-3">
      <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="$emit('save-schema')"
        ><Download aria-hidden="true" />JSON-Schema</Button
      >
      <Button size="sm" variant="ghost" shape="pill" :disabled="busy" @click="$emit('save-linked')"
        >Beispiel mit Verknüpfungen</Button
      >
      <Button size="sm" variant="ghost" shape="pill" :disabled="busy" @click="$emit('save-assignment')"
        >Beispiel für einen Auftrag</Button
      >
    </div>
  </Card>
</template>
