<script setup lang="ts">
import type { SelectItem } from '@nuxt/ui'
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import RecordPicker from '~/components/molecules/RecordPicker.vue'
import { actionLabels, availableResources, sectionLabels, type Target } from '~/lib/platform-transfer'
import { portalCardClass } from '~/lib/tones'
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

const kindItems = computed<SelectItem[][]>(() =>
  filteredGroups.value.map((item) => [
    { type: 'label' as const, label: item.label },
    ...item.entries.map((entry) => ({ label: entry.label[0], value: entry.kind })),
  ]),
)

const actionItems = computed(() =>
  props.selection.actions.map((choice) => ({ label: actionLabels[choice], value: choice })),
)

function onKindUpdate(value: unknown) {
  if (typeof value === 'string') kind.value = value
}

function onActionUpdate(value: unknown) {
  const match = props.selection.actions.find((choice) => choice === value)
  if (match) action.value = match
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-4 p-4' }">
    <div class="grid gap-2">
      <h3 class="font-display font-semibold">Kursdateien</h3>
      <p class="text-sm text-muted-foreground">
        Für Kurse und Aufträge mit Anhängen oder mehrere JSON-Dateien aus einem ZIP.
      </p>
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        icon="i-lucide-file-json"
        to="/courses/exchange"
        >Kursdaten übertragen</UButton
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
      <UButton
        v-if="resourceSearch.trim()"
        type="button"
        size="sm"
        color="neutral"
        variant="ghost"
        class="justify-self-start rounded-full"
        :disabled="busy"
        @click="resourceSearch = ''"
      >
        Filter zurücksetzen
      </UButton>
      <label class="grid min-w-0 gap-1 text-sm"
        >Bereich<USelect
          :model-value="kind"
          :items="kindItems"
          value-key="value"
          label-key="label"
          class="w-full min-w-0 truncate"
          :disabled="busy"
          @update:model-value="onKindUpdate"
      /></label>
      <label class="grid min-w-0 gap-1 text-sm"
        >Aktion<USelect
          :model-value="action"
          :items="actionItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="onActionUpdate"
      /></label>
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
          >Datensatz-ID<UInput
            :model-value="target"
            :disabled="busy"
            class="w-full font-mono"
            placeholder="UUID"
            @update:model-value="target = String($event ?? '')"
        /></label>
      </template>
      <p v-if="['update', 'archive'].includes(action) && !revision" class="text-xs text-muted-foreground">
        Lies den Datensatz zuerst, um seine aktuelle Version zu erhalten.
      </p>
      <UButton
        :disabled="busy"
        color="neutral"
        variant="soft"
        class="rounded-full"
        @click="$emit('scaffold')"
        >{{ showTarget && !target ? 'Beispiel einsetzen' : 'Plan in den Editor laden' }}</UButton
      >
    </div>
    <div class="grid gap-2 border-t border-hairline pt-3">
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        icon="i-lucide-download"
        :disabled="busy"
        @click="$emit('save-schema')"
        >JSON-Schema</UButton
      >
      <UButton
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="busy"
        @click="$emit('save-linked')"
        >Beispiel mit Verknüpfungen</UButton
      >
      <UButton
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="busy"
        @click="$emit('save-assignment')"
        >Beispiel für einen Auftrag</UButton
      >
    </div>
  </UCard>
</template>
