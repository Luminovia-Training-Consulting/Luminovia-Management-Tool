<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import type { LedgerStatusFilter } from '~/composables/useFinanceLedger'
import { money } from '~/lib/finance'
import type { AccountingRequestSource, LedgerRow } from '~/lib/finance-ledger-schema'

defineProps<{
  sources: AccountingRequestSource[]
  source?: AccountingRequestSource
  sourceLabels: Record<AccountingRequestSource, string>
  busy: boolean
  exportsOnly: boolean
  selectedCount: number
  loadedCount?: number
  selectedTotals?: { currency: LedgerRow['currency']; total: string; paid: string; outstanding: string }[]
  success: string
  errorText: string
}>()
const search = defineModel<string>('search', { required: true })
const statusFilter = defineModel<LedgerStatusFilter>('statusFilter', { required: true })
const emit = defineEmits<{
  switchSource: [value?: string]
  searchSubmit: []
  export: [format: 'csv' | 'json']
  selectAll: []
  clearSelection: []
}>()

const statusPills: { value: LedgerStatusFilter; label: string }[] = [
  { value: 'all', label: 'Alle' },
  { value: 'open', label: 'Offen' },
  { value: 'paid', label: 'Bezahlt' },
  { value: 'submitted', label: 'Eingereicht' },
  { value: 'closed', label: 'Storniert/Abgelehnt' },
]

function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv' || format === 'json') emit('export', format)
}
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
  <div class="flex flex-wrap gap-1.5" role="group" aria-label="Statusfilter">
    <Button
      v-for="pill in statusPills"
      :key="pill.value"
      type="button"
      size="sm"
      shape="pill"
      :disabled="busy"
      :variant="statusFilter === pill.value ? 'default' : 'outline'"
      @click="statusFilter = pill.value"
    >
      {{ pill.label }}
    </Button>
  </div>
  <Card v-if="exportsOnly" accent="yellow" class="space-y-3 rounded-2xl p-4">
    <p class="font-medium tabular-nums">{{ selectedCount }} von maximal 100 Rechnungen ausgewählt</p>
    <p class="text-sm text-muted-foreground">
      Der Export speichert eine Momentaufnahme im System. Die Beträge verwenden die Originalwährung.
      Steueranteile sind nicht erfasst.
    </p>
    <div v-if="selectedTotals?.length" class="flex flex-wrap items-center gap-2 text-xs tabular-nums">
      <strong class="font-medium text-muted-foreground">Auswahl-Summe:</strong>
      <Badge v-for="sum in selectedTotals" :key="sum.currency" variant="neutral">
        {{ sum.currency }} · Gesamt {{ money(sum.total, sum.currency) }} · Bezahlt
        {{ money(sum.paid, sum.currency) }} · Offen {{ money(sum.outstanding, sum.currency) }}
      </Badge>
    </div>
    <div class="flex flex-wrap items-center gap-2">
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
      <FinanceExportMenu
        variant="default"
        :options="['csv', 'json']"
        :label="selectedCount ? `Exportieren (${selectedCount})` : 'Exportieren'"
        :disabled="busy || !selectedCount"
        @select="onExportSelect"
      />
    </div>
    <Alert v-if="success" tone="success">{{ success }}</Alert>
  </Card>
  <template v-else-if="loadedCount">
    <div class="flex flex-wrap items-center justify-between gap-2 text-sm">
      <Checkbox
        :model-value="Boolean(loadedCount && selectedCount === loadedCount)"
        :disabled="busy"
        @update:model-value="$event ? emit('selectAll') : emit('clearSelection')"
      >
        Alle geladenen auswählen ({{ loadedCount }})
      </Checkbox>
      <FinanceExportMenu
        :options="['csv', 'json']"
        :label="selectedCount ? `Exportieren (${selectedCount})` : 'Exportieren'"
        :disabled="busy || !loadedCount"
        @select="onExportSelect"
      />
    </div>
    <BulkSelectionBar
      :count="selectedCount"
      :total="loadedCount"
      :busy="busy"
      @select-all="emit('selectAll')"
      @clear="emit('clearSelection')"
    >
      <template v-if="selectedTotals?.length">
        <Badge v-for="sum in selectedTotals" :key="sum.currency" variant="neutral" class="tabular-nums">
          {{ sum.currency }} · Gesamt {{ money(sum.total, sum.currency) }} · Bezahlt
          {{ money(sum.paid, sum.currency) }} · Offen {{ money(sum.outstanding, sum.currency) }}
        </Badge>
      </template>
    </BulkSelectionBar>
  </template>
  <Alert v-if="errorText" tone="destructive">{{ errorText }}</Alert>
</template>
