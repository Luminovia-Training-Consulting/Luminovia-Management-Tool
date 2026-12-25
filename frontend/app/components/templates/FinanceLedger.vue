<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import FinanceLedgerRow from '~/components/molecules/FinanceLedgerRow.vue'
import FinanceLedgerToolbar from '~/components/molecules/FinanceLedgerToolbar.vue'
const FinanceSpending = defineAsyncComponent(() => import('~/components/organisms/FinanceSpending.vue'))
const FinanceJournal = defineAsyncComponent(() => import('~/components/templates/FinanceJournal.vue'))
const FinanceSettlement = defineAsyncComponent(() => import('~/components/templates/FinanceSettlement.vue'))
import { ledgerSourceLabels, ledgerStatuses, useFinanceLedger } from '~/composables/useFinanceLedger'
import type { FinanceRequest, FinanceScope } from '~/lib/finance-routes'

const props = defineProps<{ request: FinanceRequest; scope: FinanceScope; exportsOnly: boolean }>()
const {
  busy,
  failure,
  search,
  statusFilter,
  sources,
  source,
  filteredRows,
  more,
  selected,
  selectedCurrencyTotals,
  success,
  errorText,
  canJournal,
  manager,
  panel,
  initial,
  linked,
  saved,
  closePanel,
  savedCustomer,
  denied,
  load,
  switchSource,
  toggle,
  selectAllLoaded,
  clearSelection,
  exportSelection,
  exportDatev,
  pdf,
} = useFinanceLedger(props)

const exportOptions = computed<FinanceExportOption[]>(() =>
  !props.exportsOnly && filteredRows.value.length && !busy.value ? ['datev', 'print'] : ['print'],
)

function onExportSelect(format: FinanceExportOption) {
  if (format === 'datev') exportDatev()
  else if (format === 'print') window.print()
}
</script>
<template>
  <section class="space-y-4" :aria-label="exportsOnly ? 'Rechnungen exportieren' : 'Rechnungsbuch'">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-lg font-semibold tracking-tight">
        {{ exportsOnly ? 'Rechnungen exportieren' : 'Rechnungsbuch' }}
      </h3>
      <FinanceExportMenu class="print:hidden" :options="exportOptions" @select="onExportSelect" />
    </div>
    <AsyncState v-if="linked && (busy || !panel) && !failure" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load()" />
    <template v-else>
      <FinanceSettlement
        v-if="panel"
        :request="request"
        :invoice="panel === 'new' ? undefined : panel"
        :manager="manager"
        :company="scope === 'company'"
        :initial="initial"
        @close="closePanel"
        @denied="denied"
        @saved="savedCustomer"
      />
      <template v-if="!linked">
        <UAlert v-if="saved" color="success" variant="soft" role="status" title="Buchung gespeichert." />
        <UButton
          v-if="scope === 'personal' && !exportsOnly"
          color="primary"
          variant="soft"
          icon="i-lucide-file-plus-2"
          to="/finance?invoice=new"
          class="rounded-full ring-1 ring-inset ring-primary/25"
        >
          Eigene Rechnung einreichen
        </UButton>
        <UButton
          v-if="manager && source === 'customer' && !exportsOnly"
          color="primary"
          variant="solid"
          icon="i-lucide-plus"
          class="rounded-full"
          :disabled="busy"
          @click="panel = 'new'"
        >
          Kundenrechnung erfassen
        </UButton>
        <FinanceJournal v-if="canJournal && exportsOnly" />
        <FinanceSpending
          v-if="scope === 'company' && source === 'company'"
          :request="request"
          :exports-only="exportsOnly"
        />
        <FinanceLedgerToolbar
          v-model:search="search"
          v-model:status-filter="statusFilter"
          :sources="sources"
          :source="source"
          :source-labels="ledgerSourceLabels"
          :busy="busy"
          :exports-only="exportsOnly"
          :selected-count="selected.length"
          :loaded-count="filteredRows.length"
          :selected-totals="selectedCurrencyTotals"
          :success="success"
          :error-text="errorText"
          @switch-source="switchSource"
          @search-submit="load()"
          @select-all="selectAllLoaded"
          @clear-selection="clearSelection"
          @export="exportSelection"
        />
        <FinanceLedgerRow
          v-for="row in filteredRows"
          :key="row.id"
          :row="row"
          :status-label="ledgerStatuses[row.status]"
          :exports-only="exportsOnly"
          :selected="selected.includes(row.id)"
          :selection-full="exportsOnly && selected.length >= 100"
          :busy="busy"
          @toggle="toggle"
          @pdf="pdf"
          @inspect="panel = $event"
        />
        <AsyncState v-if="busy && !filteredRows.length" state="loading" />
        <AsyncState v-else-if="!filteredRows.length" state="empty" />
        <InfiniteSentinel v-if="more && !busy" @visible="load(true)" />
      </template>
    </template>
  </section>
</template>
