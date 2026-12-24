<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import { FilePlus2, Plus, Printer } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceLedgerRow from '~/components/molecules/FinanceLedgerRow.vue'
import FinanceLedgerToolbar from '~/components/molecules/FinanceLedgerToolbar.vue'
const FinanceSpending = defineAsyncComponent(() => import('~/components/organisms/FinanceSpending.vue'))
const FinanceJournal = defineAsyncComponent(() => import('~/components/templates/FinanceJournal.vue'))
const FinanceSettlement = defineAsyncComponent(() => import('~/components/templates/FinanceSettlement.vue'))
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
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

function printSummary() {
  window.print()
}
</script>
<template>
  <section class="space-y-4" :aria-label="exportsOnly ? 'Rechnungen exportieren' : 'Rechnungsbuch'">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-lg font-semibold tracking-tight">
        {{ exportsOnly ? 'Rechnungen exportieren' : 'Rechnungsbuch' }}
      </h3>
      <div class="flex flex-wrap items-center gap-2 print:hidden">
        <ExportButton format="csv" :disabled="busy || !filteredRows.length" @click="exportDatev">
          DATEV CSV
        </ExportButton>
        <Button type="button" variant="outline" size="sm" shape="pill" @click="printSummary">
          <Printer aria-hidden="true" />Drucken
        </Button>
      </div>
    </div>
    <AsyncState v-if="linked && busy" state="loading" />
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
        <Alert v-if="saved" tone="success">Buchung gespeichert.</Alert>
        <Button v-if="scope === 'personal' && !exportsOnly" variant="tinted" shape="pill" as-child>
          <RouterLink to="/finance?invoice=new"
            ><FilePlus2 aria-hidden="true" />Eigene Rechnung einreichen</RouterLink
          >
        </Button>
        <Button
          v-if="manager && source === 'customer' && !exportsOnly"
          shape="pill"
          :disabled="busy"
          @click="panel = 'new'"
          ><Plus aria-hidden="true" />Kundenrechnung erfassen</Button
        >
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
