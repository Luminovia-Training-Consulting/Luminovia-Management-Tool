<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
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
  success: string
  errorText: string
}>()
const search = defineModel<string>('search', { required: true })
const emit = defineEmits<{
  switchSource: [value?: string]
  searchSubmit: []
  export: [format: 'csv' | 'json']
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
    <Button type="submit" variant="outline" :disabled="busy">Suchen</Button>
  </form>
  <Card v-if="exportsOnly" class="space-y-2">
    <p>{{ selectedCount }} von maximal 100 Rechnungen ausgewählt</p>
    <p class="text-sm text-muted-foreground">
      Der Export speichert eine Momentaufnahme im System. Die Beträge verwenden die Originalwährung.
      Steueranteile sind nicht erfasst.
    </p>
    <div class="flex flex-wrap gap-2">
      <Button :disabled="busy || !selectedCount" @click="emit('export', 'csv')">CSV exportieren</Button>
      <Button :disabled="busy || !selectedCount" variant="outline" @click="emit('export', 'json')"
        >JSON exportieren</Button
      >
    </div>
    <p role="status" class="break-words">{{ success }}</p>
  </Card>
  <p v-if="errorText" role="alert" class="text-destructive">{{ errorText }}</p>
</template>
