<script setup lang="ts">
import { computed } from 'vue'
import { Download, RefreshCw, Search } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import DataTable from '~/components/ui/DataTable.vue'
import Input from '~/components/ui/Input.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { SettlementJournal } from '../../../shared/finance/settlement-journal-schema'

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
  exportCsv: [items: SettlementJournal['items']]
}>()

const kindLabels: Record<SettlementJournal['items'][number]['kind'], string> = {
  customer_credit: 'Kundengutschrift',
  customer_refund: 'Kundenerstattung',
  lecturer_repayment: 'Honorarrückzahlung',
  expense_reimbursement: 'Auslagenerstattung',
}

const filteredItems = computed(() => {
  const items = props.report?.items ?? []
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
</script>

<template>
  <Card accent="yellow" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 space-y-0.5">
        <h3 class="font-display text-lg font-semibold tracking-tight">Abrechnungsjournal</h3>
        <p class="text-sm text-muted-foreground">
          Buchungen für Gutschriften, Erstattungen und Honorarrückzahlungen im gewählten Zeitraum.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          shape="pill"
          size="sm"
          :disabled="!report || !filteredItems.length || loading"
          @click="emit('exportCsv', filteredItems)"
        >
          <Download class="size-4" aria-hidden="true" />
          CSV exportieren
        </Button>
      </div>
    </header>

    <form
      class="grid gap-3 sm:grid-cols-[10.5rem_10.5rem_1fr_auto] sm:items-end"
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
          ? 'Keine Buchungen entsprechen dem Suchbegriff.'
          : 'Keine Journalbuchungen im gewählten Zeitraum.'
      "
    />
    <template v-else-if="report">
      <div v-if="report.totals.length" class="flex flex-wrap gap-2">
        <Badge
          v-for="total in report.totals"
          :key="`${total.kind}:${total.currency}`"
          variant="neutral"
          class="tabular-nums"
        >
          {{ kindLabels[total.kind] }}: Saldo {{ money(total.net, total.currency) }}
        </Badge>
      </div>
      <DataTable caption="Abrechnungsjournal">
        <thead>
          <tr>
            <th class="px-4 py-2.5">Datum</th>
            <th class="px-4 py-2.5">Vorgang</th>
            <th class="px-4 py-2.5">Referenz</th>
            <th class="px-4 py-2.5">Status</th>
            <th class="px-4 py-2.5 text-right">Betrag</th>
            <th class="px-4 py-2.5">Buchung</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="item in filteredItems"
            :key="`${item.kind}:${item.id}:${item.reverses_id ?? 'orig'}`"
            class="border-t border-hairline/70"
          >
            <td class="px-4 py-2.5 whitespace-nowrap tabular-nums">
              {{ invoiceDate(item.effective_on) }}
            </td>
            <td class="px-4 py-2.5 whitespace-nowrap">{{ kindLabels[item.kind] }}</td>
            <td class="px-4 py-2.5 wrap-anywhere">{{ item.reference }}</td>
            <td class="px-4 py-2.5 whitespace-nowrap">
              <Badge :variant="item.reverses_id ? 'warning' : 'success'">
                {{ item.reverses_id ? 'Storniert' : 'Erfasst' }}
              </Badge>
            </td>
            <td class="px-4 py-2.5 text-right font-medium whitespace-nowrap tabular-nums">
              {{ money(item.amount, item.currency) }}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-muted-foreground" :title="item.id">
              {{ item.id.slice(0, 8) }}
            </td>
          </tr>
        </tbody>
      </DataTable>
    </template>
  </Card>
</template>
