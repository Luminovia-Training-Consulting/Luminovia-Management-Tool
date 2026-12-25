<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { endOfMonth, format, startOfMonth, startOfYear, subDays, subMonths } from 'date-fns'
import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { financeCurrencies, invoiceDate, money } from '~/lib/finance'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  filterSettlementJournal,
  type SettlementJournalFile,
  type SettlementJournalFilter,
} from '../../../shared/finance/settlement-journal'
import {
  settlementJournalKind,
  type SettlementJournal,
} from '../../../shared/finance/settlement-journal-schema'

const from = defineModel<string>('from', { required: true })
const to = defineModel<string>('to', { required: true })
const search = defineModel<string>('search', { required: true })

const props = defineProps<{
  report?: SettlementJournal
  loading: boolean
  error?: 'denied' | 'unavailable'
  periodValid: boolean
}>()

const emit = defineEmits<{
  load: []
  export: [filter: SettlementJournalFilter, file: SettlementJournalFile, itemKeys: string[], search: string]
}>()

const kindLabels: Record<SettlementJournal['items'][number]['kind'], string> = {
  customer_credit: 'Kundengutschrift',
  customer_refund: 'Kundenerstattung',
  lecturer_repayment: 'Honorarrückzahlung',
  expense_reimbursement: 'Auslagenerstattung',
}

const filters = reactive<SettlementJournalFilter>({ kind: '', currency: '', posting: '' })
const selectedKeys = shallowRef<string[]>([])
const selectedSet = computed(() => new Set(selectedKeys.value))
const copiedKey = ref('')
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copiedTimer))

function itemKey(item: SettlementJournal['items'][number]) {
  return `${item.kind}:${item.id}:${item.reverses_id ?? 'orig'}`
}

async function copyText(text: string, key: string) {
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    copiedKey.value = key
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 1800)
  } catch {
    copiedKey.value = ''
  }
}

function formatSignedCents(cents: bigint): string {
  return cents < 0n ? `-${accountingAmount(-cents)}` : accountingAmount(cents)
}

function applyPreset(preset: 'this_month' | 'last_month' | 'last_90' | 'this_year') {
  const now = new Date()
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 12)
  if (preset === 'this_month') {
    from.value = format(startOfMonth(today), 'yyyy-MM-dd')
    to.value = format(today, 'yyyy-MM-dd')
  } else if (preset === 'last_month') {
    const prev = subMonths(startOfMonth(today), 1)
    from.value = format(prev, 'yyyy-MM-dd')
    to.value = format(endOfMonth(prev), 'yyyy-MM-dd')
  } else if (preset === 'last_90') {
    from.value = format(subDays(today, 89), 'yyyy-MM-dd')
    to.value = format(today, 'yyyy-MM-dd')
  } else {
    from.value = format(startOfYear(today), 'yyyy-MM-dd')
    to.value = format(today, 'yyyy-MM-dd')
  }
  emit('load')
}

const scopedReport = computed(() =>
  props.report ? filterSettlementJournal(props.report, filters) : undefined,
)

const filteredItems = computed(() => {
  const items = scopedReport.value?.items ?? []
  const query = search.value.trim().toLocaleLowerCase('de')
  if (!query) return items
  return items.filter((item) => {
    const haystack = [
      kindLabels[item.kind],
      item.reference,
      item.currency,
      item.amount,
      item.effective_on,
      item.id,
      item.reverses_id ? 'storniert' : 'erfasst',
    ]
      .join(' ')
      .toLocaleLowerCase('de')
    return haystack.includes(query)
  })
})

const selectedItems = computed(() =>
  filteredItems.value.filter((item) => selectedSet.value.has(itemKey(item))),
)

const selectedTotals = computed(() => {
  const byCurrency = new Map<SettlementJournal['items'][number]['currency'], bigint>()
  for (const item of selectedItems.value) {
    const amount = accountingCents(item.amount)
    const signed = item.reverses_id ? -amount : amount
    byCurrency.set(item.currency, (byCurrency.get(item.currency) ?? 0n) + signed)
  }
  return [...byCurrency.entries()].map(([currency, net]) => ({
    currency,
    net: formatSignedCents(net),
  }))
})

watch(filteredItems, (next) => {
  const valid = new Set(next.map(itemKey))
  selectedKeys.value = selectedKeys.value.filter((key) => valid.has(key))
})

function toggleSelection(key: string, checked: boolean) {
  const next = new Set(selectedKeys.value)
  if (checked) next.add(key)
  else next.delete(key)
  selectedKeys.value = [...next]
}

function selectAllFiltered() {
  selectedKeys.value = filteredItems.value.map(itemKey)
}

function clearSelection() {
  selectedKeys.value = []
}

function emitExport(file: SettlementJournalFile) {
  emit('export', { ...filters }, file, selectedItems.value.map(itemKey), search.value.trim())
}

function journalDatevAccounts(kind: SettlementJournal['items'][number]['kind']) {
  // SKR03 mapping (never use revenue account 8400 for cash payouts/refunds):
  // - customer_credit: Soll 8736 (Erlösschmälerungen) / Haben 10000 (Debitor)
  // - customer_refund: Soll 10000 (Debitor) / Haben 1200 (Bank)
  // - lecturer_repayment: Soll 1200 (Bank) / Haben 70000 (Kreditor)
  // - expense_reimbursement: Soll 70000 (Kreditor) / Haben 1200 (Bank)
  switch (kind) {
    case 'customer_credit':
      return { account: '8736', contraAccount: '10000' }
    case 'customer_refund':
      return { account: '10000', contraAccount: '1200' }
    case 'lecturer_repayment':
      return { account: '1200', contraAccount: '70000' }
    case 'expense_reimbursement':
      return { account: '70000', contraAccount: '1200' }
  }
}

function exportDatev() {
  const targets = selectedItems.value.length ? selectedItems.value : filteredItems.value
  if (!targets.length) return
  downloadDatevCsv(
    `luminovia-abrechnungsjournal-datev-${from.value}-${to.value}.csv`,
    targets.map((item) => ({
      amount: item.amount,
      debitCredit: item.reverses_id ? 'H' : 'S',
      currency: item.currency,
      documentDate: item.effective_on,
      reference: item.reference,
      bookingText: `${kindLabels[item.kind]} ${item.reference}`.trim(),
      ...journalDatevAccounts(item.kind),
    })),
    {
      periodStart: from.value,
      periodEnd: to.value,
      description: 'Abrechnungsjournal',
    },
  )
}
const exportOptions = computed<FinanceExportOption[]>(() => {
  const list: FinanceExportOption[] = []
  if (filteredItems.value.length) list.push('csv', 'datev', 'json')
  if (scopedReport.value?.totals.length) list.push('summary-csv')
  return list
})

function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv') emitExport('csv')
  else if (format === 'datev') exportDatev()
  else if (format === 'summary-csv') emitExport('totals_csv')
  else if (format === 'json') emitExport('json')
}

type JournalItem = SettlementJournal['items'][number]

const kindItems = computed(() => [
  selectItem('Alle', ''),
  ...settlementJournalKind.options.map((k) => selectItem(kindLabels[k], k)),
])
const currencyItems = computed(() => [
  selectItem('Alle', ''),
  ...financeCurrencies.map((c) => selectItem(c, c)),
])
const postingItems = [
  selectItem('Alle', ''),
  selectItem('Erfasst', 'recorded'),
  selectItem('Storniert', 'reversed'),
]

function onKindChange(value: unknown) {
  filters.kind = fromSelectValue(value) as SettlementJournalFilter['kind']
}
function onCurrencyChange(value: unknown) {
  filters.currency = fromSelectValue(value) as SettlementJournalFilter['currency']
}
function onPostingChange(value: unknown) {
  filters.posting = fromSelectValue(value) as SettlementJournalFilter['posting']
}

const journalColumns: TableColumn<JournalItem>[] = [
  {
    id: 'select',
    header: 'Auswahl',
    meta: { class: { th: 'w-10 px-3 py-2.5', td: 'px-3 py-2.5' } },
  },
  {
    accessorKey: 'effective_on',
    header: 'Datum',
    meta: {
      class: {
        th: 'px-4 py-2.5 text-left',
        td: 'px-4 py-2.5 whitespace-nowrap tabular-nums text-default',
      },
    },
  },
  {
    accessorKey: 'kind',
    header: 'Vorgang',
    meta: {
      class: {
        th: 'px-4 py-2.5 text-left',
        td: 'px-4 py-2.5 whitespace-nowrap text-default',
      },
    },
  },
  {
    accessorKey: 'reference',
    header: 'Referenz',
    meta: {
      class: {
        th: 'px-4 py-2.5 text-left',
        td: 'px-4 py-2.5 whitespace-normal wrap-anywhere text-default',
      },
    },
  },
  {
    id: 'status',
    header: 'Status',
    meta: {
      class: {
        th: 'px-4 py-2.5 text-left',
        td: 'px-4 py-2.5 whitespace-nowrap',
      },
    },
  },
  {
    accessorKey: 'amount',
    header: 'Betrag',
    meta: {
      class: {
        th: 'px-4 py-2.5 text-right',
        td: 'px-4 py-2.5 text-right font-medium whitespace-nowrap tabular-nums text-default',
      },
    },
  },
  {
    accessorKey: 'id',
    header: 'Buchung',
    meta: {
      class: {
        th: 'px-4 py-2.5 text-left',
        td: 'px-4 py-2.5 font-mono text-xs text-muted',
      },
    },
  },
]

const tableUi = {
  root: 'w-full min-w-0 overflow-x-auto rounded-2xl border border-hairline bg-default shadow-2xs',
  base: 'w-full border-collapse text-left text-sm',
  thead: 'bg-surface-muted/60',
  tbody: 'divide-y divide-hairline/70 [&>tr]:transition-colors [&>tr:hover]:bg-surface-muted/40',
  th: 'px-4 py-2.5 font-display text-xs font-semibold tracking-wider text-muted uppercase',
  td: 'px-4 py-2.5 text-sm text-default',
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'yellow' })" :ui="{ body: 'grid min-w-0 gap-4' }">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 space-y-0.5">
        <h3 class="font-display text-lg font-semibold tracking-tight">Abrechnungsjournal</h3>
        <p class="text-sm text-muted">
          Buchungen für Gutschriften, Erstattungen, Auslagenerstattungen und Honorarrückzahlungen im gewählten
          Zeitraum.
        </p>
      </div>
      <FinanceExportMenu
        :options="exportOptions"
        :label="selectedItems.length ? `Exportieren (${selectedItems.length})` : 'Exportieren'"
        :disabled="!report || !exportOptions.length || loading"
        @select="onExportSelect"
      />
    </header>

    <div class="flex flex-wrap gap-2" role="group" aria-label="Zeitraum-Schnellauswahl">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="loading"
        @click="applyPreset('this_month')"
      >
        Diesen Monat
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="loading"
        @click="applyPreset('last_month')"
      >
        Letzter Monat
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="loading"
        @click="applyPreset('last_90')"
      >
        Letzte 90 Tage
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="loading"
        @click="applyPreset('this_year')"
      >
        Dieses Jahr
      </UButton>
    </div>

    <form
      class="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 xl:items-end"
      @submit.prevent="emit('load')"
    >
      <label class="grid min-w-0 gap-1 text-xs font-medium text-muted">
        Von
        <UInput v-model="from" type="date" required :disabled="loading" class="w-full" />
      </label>
      <label class="grid min-w-0 gap-1 text-xs font-medium text-muted">
        Bis
        <UInput v-model="to" type="date" required :disabled="loading" class="w-full" />
      </label>
      <label class="grid min-w-0 gap-1 text-xs font-medium text-muted">
        Vorgang
        <USelect
          aria-label="Vorgang"
          :items="kindItems"
          value-key="value"
          label-key="label"
          :model-value="toSelectValue(filters.kind)"
          :disabled="loading"
          class="w-full"
          @update:model-value="onKindChange"
        />
      </label>
      <label class="grid min-w-0 gap-1 text-xs font-medium text-muted">
        Währung
        <USelect
          aria-label="Währung"
          :items="currencyItems"
          value-key="value"
          label-key="label"
          :model-value="toSelectValue(filters.currency)"
          :disabled="loading"
          class="w-full"
          @update:model-value="onCurrencyChange"
        />
      </label>
      <label class="grid min-w-0 gap-1 text-xs font-medium text-muted">
        Buchung
        <USelect
          aria-label="Buchung"
          :items="postingItems"
          value-key="value"
          label-key="label"
          :model-value="toSelectValue(filters.posting)"
          :disabled="loading"
          class="w-full"
          @update:model-value="onPostingChange"
        />
      </label>
      <label class="grid min-w-0 gap-1 text-xs font-medium text-muted xl:col-span-2">
        Suche
        <UInput
          v-model="search"
          type="search"
          icon="i-lucide-search"
          placeholder="Referenz, Vorgang, Währung …"
          :disabled="loading"
          class="w-full"
        />
      </label>
      <UButton
        type="submit"
        icon="i-lucide-refresh-cw"
        class="justify-self-start rounded-full"
        :disabled="!periodValid || loading"
      >
        Laden
      </UButton>
    </form>

    <UAlert
      v-if="!periodValid"
      color="warning"
      variant="subtle"
      role="status"
      description="Bitte einen gültigen Zeitraum mit höchstens 366 Tagen auswählen."
    />

    <AsyncState v-if="error" :state="error" @retry="emit('load')" />
    <AsyncState v-else-if="loading && !report" state="loading" />
    <AsyncState
      v-else-if="report && !filteredItems.length"
      state="empty"
      :message="
        report.items.length
          ? 'Keine Buchungen entsprechen den aktuellen Filtern.'
          : 'Keine Journalbuchungen im gewählten Zeitraum.'
      "
    />
    <template v-else-if="report && scopedReport">
      <div v-if="scopedReport.totals.length" class="flex flex-wrap gap-2">
        <UBadge
          v-for="total in scopedReport.totals"
          :key="`${total.kind}:${total.currency}`"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          {{ kindLabels[total.kind] }}: Saldo {{ money(total.net, total.currency) }}
        </UBadge>
      </div>
      <BulkSelectionBar
        :count="selectedItems.length"
        :total="filteredItems.length"
        @select-all="selectAllFiltered"
        @clear="clearSelection"
      >
        <template v-if="selectedTotals.length">
          <UBadge
            v-for="sum in selectedTotals"
            :key="sum.currency"
            color="info"
            variant="subtle"
            class="tabular-nums"
          >
            {{ sum.currency }}: {{ money(sum.net, sum.currency) }}
          </UBadge>
        </template>
      </BulkSelectionBar>
      <UTable
        :data="filteredItems"
        :columns="journalColumns"
        caption="Abrechnungsjournal"
        :get-row-id="itemKey"
        :ui="tableUi"
      >
        <template #select-header>
          <UCheckbox
            :model-value="filteredItems.length > 0 && selectedItems.length === filteredItems.length"
            aria-label="Alle Buchungen auswählen"
            @update:model-value="$event === true ? selectAllFiltered() : clearSelection()"
          />
        </template>
        <template #select-cell="{ row }">
          <UCheckbox
            :model-value="selectedSet.has(itemKey(row.original))"
            :aria-label="'Buchung ' + row.original.reference + ' auswählen'"
            @update:model-value="toggleSelection(itemKey(row.original), $event === true)"
          />
        </template>
        <template #effective_on-cell="{ row }">
          {{ invoiceDate(row.original.effective_on) }}
        </template>
        <template #kind-cell="{ row }">
          {{ kindLabels[row.original.kind] }}
        </template>
        <template #reference-cell="{ row }">
          <span class="inline-flex items-center gap-1.5">
            <span>{{ row.original.reference }}</span>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="xs"
              square
              class="size-6 min-h-0 shrink-0 rounded-full p-0"
              :icon="copiedKey === 'ref-' + itemKey(row.original) ? 'i-lucide-check' : 'i-lucide-copy'"
              :ui="{ leadingIcon: 'size-3' }"
              :aria-label="'Referenz ' + row.original.reference + ' kopieren'"
              @click="copyText(row.original.reference, 'ref-' + itemKey(row.original))"
            />
          </span>
        </template>
        <template #status-cell="{ row }">
          <UBadge :color="row.original.reverses_id ? 'warning' : 'success'" variant="subtle">
            {{ row.original.reverses_id ? 'Storniert' : 'Erfasst' }}
          </UBadge>
        </template>
        <template #amount-cell="{ row }">
          {{ row.original.reverses_id ? '−' : '' }}{{ money(row.original.amount, row.original.currency) }}
        </template>
        <template #id-cell="{ row }">
          <span class="inline-flex items-center gap-1" :title="row.original.id">
            <span>{{ row.original.id.slice(0, 8) }}</span>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="xs"
              square
              class="size-6 min-h-0 shrink-0 rounded-full p-0"
              :icon="copiedKey === 'id-' + itemKey(row.original) ? 'i-lucide-check' : 'i-lucide-copy'"
              :ui="{ leadingIcon: 'size-3' }"
              :aria-label="'Buchungs-ID ' + row.original.id + ' kopieren'"
              @click="copyText(row.original.id, 'id-' + itemKey(row.original))"
            />
          </span>
        </template>
        <template #empty>Keine Journalbuchungen im gewählten Zeitraum.</template>
      </UTable>
    </template>
  </UCard>
</template>
