<script setup lang="ts">
import { DateTime } from 'luxon'
import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import { Check, Copy, RefreshCw, Search } from 'lucide-vue-next'
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import DataTable from '~/components/ui/DataTable.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { financeCurrencies, invoiceDate, money } from '~/lib/finance'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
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
  const today = DateTime.local().startOf('day')
  if (preset === 'this_month') {
    from.value = today.startOf('month').toISODate()!
    to.value = today.toISODate()!
  } else if (preset === 'last_month') {
    const prev = today.minus({ months: 1 })
    from.value = prev.startOf('month').toISODate()!
    to.value = prev.endOf('month').toISODate()!
  } else if (preset === 'last_90') {
    from.value = today.minus({ days: 89 }).toISODate()!
    to.value = today.toISODate()!
  } else {
    from.value = today.startOf('year').toISODate()!
    to.value = today.toISODate()!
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
      account: item.kind === 'expense_reimbursement' ? '4660' : '8400',
      contraAccount: item.kind === 'customer_credit' || item.kind === 'customer_refund' ? '10000' : '70000',
    })),
    {
      periodStart: from.value,
      periodEnd: to.value,
      description: 'Abrechnungsjournal',
    },
  )
}
</script>

<template>
  <Card accent="yellow" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 space-y-0.5">
        <h3 class="font-display text-lg font-semibold tracking-tight">Abrechnungsjournal</h3>
        <p class="text-sm text-muted-foreground">
          Buchungen für Gutschriften, Erstattungen, Auslagenerstattungen und Honorarrückzahlungen im gewählten
          Zeitraum.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <ExportButton
          format="csv"
          :disabled="!report || !filteredItems.length || loading"
          @click="emitExport('csv')"
        >
          {{ selectedItems.length ? `CSV exportieren (${selectedItems.length})` : 'CSV exportieren' }}
        </ExportButton>
        <ExportButton
          format="csv"
          :disabled="!report || !filteredItems.length || loading"
          @click="exportDatev"
        >
          {{ selectedItems.length ? `DATEV CSV (${selectedItems.length})` : 'DATEV CSV' }}
        </ExportButton>
        <ExportButton
          format="csv"
          :disabled="!report || !scopedReport?.totals.length || loading"
          @click="emitExport('totals_csv')"
        >
          Summen als CSV
        </ExportButton>
        <ExportButton
          format="json"
          :disabled="!report || !filteredItems.length || loading"
          @click="emitExport('json')"
        >
          {{ selectedItems.length ? `JSON exportieren (${selectedItems.length})` : 'JSON exportieren' }}
        </ExportButton>
      </div>
    </header>

    <div class="flex flex-wrap gap-2" role="group" aria-label="Zeitraum-Schnellauswahl">
      <Button
        type="button"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="loading"
        @click="applyPreset('this_month')"
      >
        Diesen Monat
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="loading"
        @click="applyPreset('last_month')"
      >
        Letzter Monat
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="loading"
        @click="applyPreset('last_90')"
      >
        Letzte 90 Tage
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="loading"
        @click="applyPreset('this_year')"
      >
        Dieses Jahr
      </Button>
    </div>

    <form
      class="grid gap-3 sm:grid-cols-2 lg:grid-cols-[10rem_10rem_11rem_7.5rem_9.5rem_1fr_auto] lg:items-end"
      @submit.prevent="emit('load')"
    >
      <label class="grid gap-1 text-xs font-medium text-muted-foreground">
        Von
        <Input v-model="from" type="date" required :disabled="loading" />
      </label>
      <label class="grid gap-1 text-xs font-medium text-muted-foreground">
        Bis
        <Input v-model="to" type="date" required :disabled="loading" />
      </label>
      <label class="grid gap-1 text-xs font-medium text-muted-foreground">
        Vorgang
        <Select v-model="filters.kind" :disabled="loading">
          <option value="">Alle</option>
          <option v-for="k in settlementJournalKind.options" :key="k" :value="k">
            {{ kindLabels[k] }}
          </option>
        </Select>
      </label>
      <label class="grid gap-1 text-xs font-medium text-muted-foreground">
        Währung
        <Select v-model="filters.currency" :disabled="loading">
          <option value="">Alle</option>
          <option v-for="c in financeCurrencies" :key="c" :value="c">{{ c }}</option>
        </Select>
      </label>
      <label class="grid gap-1 text-xs font-medium text-muted-foreground">
        Buchung
        <Select v-model="filters.posting" :disabled="loading">
          <option value="">Alle</option>
          <option value="recorded">Erfasst</option>
          <option value="reversed">Storniert</option>
        </Select>
      </label>
      <label class="grid gap-1 text-xs font-medium text-muted-foreground">
        Suche
        <span class="relative block">
          <Search
            class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
            aria-hidden="true"
          />
          <Input
            v-model="search"
            type="search"
            placeholder="Referenz, Vorgang, Währung …"
            class="pl-9"
            :disabled="loading"
          />
        </span>
      </label>
      <Button type="submit" shape="pill" :disabled="!periodValid || loading">
        <RefreshCw class="size-4" aria-hidden="true" />
        Laden
      </Button>
    </form>

    <Alert v-if="!periodValid" tone="warning">
      Bitte einen gültigen Zeitraum mit höchstens 366 Tagen auswählen.
    </Alert>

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
        <Badge
          v-for="total in scopedReport.totals"
          :key="`${total.kind}:${total.currency}`"
          variant="neutral"
          class="tabular-nums"
        >
          {{ kindLabels[total.kind] }}: Saldo {{ money(total.net, total.currency) }}
        </Badge>
      </div>
      <div
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      >
        <Badge variant="outline" class="tabular-nums">{{ selectedItems.length }} ausgewählt</Badge>
        <Button size="sm" variant="outline" shape="pill" @click="selectAllFiltered">
          Alle auswählen ({{ filteredItems.length }})
        </Button>
        <Button v-if="selectedItems.length" size="sm" variant="ghost" shape="pill" @click="clearSelection">
          Auswahl aufheben
        </Button>
        <template v-if="selectedTotals.length">
          <strong class="font-medium text-muted-foreground">Auswahl-Saldo:</strong>
          <Badge v-for="sum in selectedTotals" :key="sum.currency" variant="info" class="tabular-nums">
            {{ sum.currency }}: {{ money(sum.net, sum.currency) }}
          </Badge>
        </template>
      </div>
      <DataTable caption="Abrechnungsjournal">
        <thead>
          <tr>
            <th class="w-10 px-3 py-2.5"><span class="sr-only">Auswahl</span></th>
            <th class="px-4 py-2.5">Datum</th>
            <th class="px-4 py-2.5">Vorgang</th>
            <th class="px-4 py-2.5">Referenz</th>
            <th class="px-4 py-2.5">Status</th>
            <th class="px-4 py-2.5 text-right">Betrag</th>
            <th class="px-4 py-2.5">Buchung</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in filteredItems" :key="itemKey(item)" class="border-t border-hairline/70">
            <td class="px-3 py-2.5">
              <Checkbox
                :model-value="selectedSet.has(itemKey(item))"
                :aria-label="'Buchung ' + item.reference + ' auswählen'"
                @update:model-value="toggleSelection(itemKey(item), $event)"
              />
            </td>
            <td class="px-4 py-2.5 whitespace-nowrap tabular-nums">
              {{ invoiceDate(item.effective_on) }}
            </td>
            <td class="px-4 py-2.5 whitespace-nowrap">{{ kindLabels[item.kind] }}</td>
            <td class="px-4 py-2.5 wrap-anywhere">
              <span class="inline-flex items-center gap-1.5">
                <span>{{ item.reference }}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  class="size-6 shrink-0 rounded-full"
                  :aria-label="'Referenz ' + item.reference + ' kopieren'"
                  @click="copyText(item.reference, 'ref-' + itemKey(item))"
                >
                  <Check v-if="copiedKey === 'ref-' + itemKey(item)" class="size-3" aria-hidden="true" />
                  <Copy v-else class="size-3" aria-hidden="true" />
                </Button>
              </span>
            </td>
            <td class="px-4 py-2.5 whitespace-nowrap">
              <Badge :variant="item.reverses_id ? 'warning' : 'success'">
                {{ item.reverses_id ? 'Storniert' : 'Erfasst' }}
              </Badge>
            </td>
            <td class="px-4 py-2.5 text-right font-medium whitespace-nowrap tabular-nums">
              {{ item.reverses_id ? '−' : '' }}{{ money(item.amount, item.currency) }}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-muted-foreground" :title="item.id">
              <span class="inline-flex items-center gap-1">
                <span>{{ item.id.slice(0, 8) }}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  class="size-6 shrink-0 rounded-full"
                  :aria-label="'Buchungs-ID ' + item.id + ' kopieren'"
                  @click="copyText(item.id, 'id-' + itemKey(item))"
                >
                  <Check v-if="copiedKey === 'id-' + itemKey(item)" class="size-3" aria-hidden="true" />
                  <Copy v-else class="size-3" aria-hidden="true" />
                </Button>
              </span>
            </td>
          </tr>
        </tbody>
      </DataTable>
    </template>
  </Card>
</template>
