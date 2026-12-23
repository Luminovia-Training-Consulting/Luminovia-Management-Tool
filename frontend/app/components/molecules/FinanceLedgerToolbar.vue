<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import type { AccountingRequestSource } from '~/lib/finance-ledger-schema'

defineProps<{
  sources: AccountingRequestSource[]
  source?: AccountingRequestSource
  sourceLabels: Record<AccountingRequestSource, string>
  busy: boolean
  exportsOnly: boolean
  selectedCount: number
  loadedCount?: number
  success: string
  errorText: string
}>()
const search = defineModel<string>('search', { required: true })
const emit = defineEmits<{
  switchSource: [value?: string]
  searchSubmit: []
  export: [format: 'csv' | 'json']
  selectAll: []
  clearSelection: []
}>()
</script>
<template>
  <form class="flex flex-wrap gap-2" @submit.prevent="emit('searchSubmit')">
    <Select
      v-if="sources.length > 1"
      :model-value="source"
      aria-label="Rechnungsart"
      class="max-w-60"
      :disabled="busy"
      @update:model-value="emit('switchSource', $event)"
      ><option v-for="item in sources" :key="item" :value="item">{{ sourceLabels[item] }}</option></Select
    >
    <SearchField
      v-model="search"
      label="Rechnungen suchen"
      placeholder="Rechnungen suchen"
      maxlength="100"
      class="min-w-0 flex-1 basis-52"
      :disabled="busy"
    />
    <Button type="submit" variant="tinted" shape="pill" :disabled="busy">Suchen</Button>
  </form>
  <Card v-if="exportsOnly" accent="yellow" class="space-y-3 rounded-2xl p-4">
    <p class="font-medium tabular-nums">{{ selectedCount }} von maximal 100 Rechnungen ausgewählt</p>
    <p class="text-sm text-muted-foreground">
      Der Export speichert eine Momentaufnahme im System. Die Beträge verwenden die Originalwährung.
      Steueranteile sind nicht erfasst.
    </p>
    <div class="flex flex-wrap gap-2">
      <Button
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy || (loadedCount !== undefined && loadedCount === 0)"
        @click="emit('selectAll')"
      >
        Alle geladenen auswählen (max. 100)
      </Button>
      <Button
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="busy || !selectedCount"
        @click="emit('clearSelection')"
      >
        Auswahl aufheben
      </Button>
      <ExportButton
        format="csv"
        variant="default"
        class="rounded-full"
        :disabled="busy || !selectedCount"
        @click="emit('export', 'csv')"
        >CSV exportieren</ExportButton
      >
      <ExportButton
        format="json"
        class="rounded-full"
        :disabled="busy || !selectedCount"
        @click="emit('export', 'json')"
        >JSON exportieren</ExportButton
      >
    </div>
    <Alert v-if="success" tone="success">{{ success }}</Alert>
  </Card>
  <Alert v-if="errorText" tone="destructive">{{ errorText }}</Alert>
</template>
