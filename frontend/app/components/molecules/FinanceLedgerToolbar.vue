<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import type { LedgerStatusFilter } from '~/composables/useFinanceLedger'
import { money } from '~/lib/finance'
import type { AccountingRequestSource, LedgerRow } from '~/lib/finance-ledger-schema'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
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

const sourceItems = computed(() => props.sources.map((item) => selectItem(props.sourceLabels[item], item)))

function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv' || format === 'json') emit('export', format)
}
</script>
<template>
  <UForm
    :state="{ search }"
    :loading-auto="false"
    class="flex flex-wrap gap-2"
    @submit="emit('searchSubmit')"
  >
    <USelect
      v-if="sources.length > 1"
      :model-value="toSelectValue(source)"
      :items="sourceItems"
      value-key="value"
      label-key="label"
      aria-label="Rechnungsart"
      class="max-w-60"
      :disabled="busy"
      @update:model-value="emit('switchSource', fromSelectValue($event) || undefined)"
    />
    <SearchField
      v-model="search"
      label="Rechnungen suchen"
      placeholder="Rechnungen suchen"
      maxlength="100"
      class="min-w-0 flex-1 basis-52"
      :disabled="busy"
    />
    <UButton type="submit" color="primary" variant="soft" class="rounded-full" :disabled="busy"
      >Suchen</UButton
    >
  </UForm>
  <div class="flex flex-wrap gap-1.5" role="group" aria-label="Statusfilter">
    <UButton
      v-for="pill in statusPills"
      :key="pill.value"
      type="button"
      size="sm"
      :color="statusFilter === pill.value ? 'primary' : 'neutral'"
      :variant="statusFilter === pill.value ? 'solid' : 'outline'"
      class="rounded-full"
      :disabled="busy"
      @click="statusFilter = pill.value"
    >
      {{ pill.label }}
    </UButton>
  </div>
  <UCard
    v-if="exportsOnly"
    :class="[portalCardClass({ accent: 'yellow' }), 'rounded-2xl']"
    :ui="{ body: 'space-y-3 p-4' }"
  >
    <p class="font-medium tabular-nums">{{ selectedCount }} von maximal 100 Rechnungen ausgewählt</p>
    <p class="text-sm text-muted">
      Der Export speichert eine Momentaufnahme im System. Die Beträge verwenden die Originalwährung.
      Steueranteile sind nicht erfasst.
    </p>
    <div v-if="selectedTotals?.length" class="flex flex-wrap items-center gap-2 text-xs tabular-nums">
      <strong class="font-medium text-muted">Auswahl-Summe:</strong>
      <UBadge v-for="sum in selectedTotals" :key="sum.currency" color="neutral" variant="outline">
        {{ sum.currency }} · Gesamt {{ money(sum.total, sum.currency) }} · Bezahlt
        {{ money(sum.paid, sum.currency) }} · Offen {{ money(sum.outstanding, sum.currency) }}
      </UBadge>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || (loadedCount !== undefined && loadedCount === 0)"
        @click="emit('selectAll')"
      >
        Alle geladenen auswählen (max. 100)
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="busy || !selectedCount"
        @click="emit('clearSelection')"
      >
        Auswahl aufheben
      </UButton>
      <FinanceExportMenu
        variant="default"
        :options="['csv', 'json']"
        :label="selectedCount ? `Exportieren (${selectedCount})` : 'Exportieren'"
        :disabled="busy || !selectedCount"
        @select="onExportSelect"
      />
    </div>
    <UAlert v-if="success" color="success" variant="soft" role="status" :title="success" />
  </UCard>
  <template v-else-if="loadedCount">
    <div class="flex flex-wrap items-center justify-between gap-2 text-sm">
      <UCheckbox
        :model-value="Boolean(loadedCount && selectedCount === loadedCount)"
        :disabled="busy"
        :label="`Alle geladenen auswählen (${loadedCount})`"
        @update:model-value="$event === true ? emit('selectAll') : emit('clearSelection')"
      />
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
        <UBadge
          v-for="sum in selectedTotals"
          :key="sum.currency"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          {{ sum.currency }} · Gesamt {{ money(sum.total, sum.currency) }} · Bezahlt
          {{ money(sum.paid, sum.currency) }} · Offen {{ money(sum.outstanding, sum.currency) }}
        </UBadge>
      </template>
    </BulkSelectionBar>
  </template>
  <UAlert v-if="errorText" color="error" variant="soft" role="alert" :title="errorText" />
</template>
