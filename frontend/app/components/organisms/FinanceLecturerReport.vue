<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { computed, ref } from 'vue'
import { money } from '~/lib/finance'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { monthLabel, type ChartSeries } from '~/lib/finance-charts'
import {
  lecturerCurrencies,
  lecturerMeasures,
  lecturerMonthValues,
  type LecturerMeasure,
} from '~/lib/finance-lecturer'
import type { StaffLecturerFinanceReport } from '~/lib/finance-lecturer-schema'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'

interface LecturerMonthRow {
  id: string
  monthLabel: string
  sessions: number
  teaching_minutes: number
  currency: string | null
  confirmed_fee: string | null
  paid: string | null
  outstanding: string | null
}

const props = defineProps<{ report: StaffLecturerFinanceReport }>()
const monthFormatter = getDateTimeFormatter('de-DE', { month: 'long', year: 'numeric', timeZone: 'UTC' })
function formatMonth(value: string) {
  const key = value.slice(0, 7)
  const parsed = new Date(key + '-01T00:00:00Z')
  return Number.isNaN(parsed.getTime()) ? key : monthFormatter.format(parsed)
}
const currencies = computed(() => lecturerCurrencies(props.report.months))
const currencyItems = computed(() => currencies.value.map((code) => selectItem(code, code)))
const chosen = ref('')
const currency = computed(() =>
  currencies.value.includes(chosen.value) ? chosen.value : (currencies.value[0] ?? ''),
)
const fmt = (value: number | string) => money(value, currency.value as 'EUR')
const trend = computed<ChartSeries[]>(() =>
  (['confirmed_fee', 'paid', 'outstanding'] as LecturerMeasure[]).map((measure) => ({
    key: measure,
    label: lecturerMeasures[measure],
    values: lecturerMonthValues(props.report.months, currency.value, measure),
  })),
)
const labels = computed(() => props.report.months.map((month) => monthLabel(month.month)))

const monthColumns: TableColumn<LecturerMonthRow>[] = [
  {
    accessorKey: 'monthLabel',
    header: 'Monat',
    meta: { class: { th: 'px-3 py-2 text-left', td: 'px-3 py-2 font-medium text-foreground' } },
  },
  {
    accessorKey: 'sessions',
    header: 'Termine',
    meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
  },
  {
    accessorKey: 'teaching_minutes',
    header: 'Min.',
    meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
  },
  {
    accessorKey: 'currency',
    header: 'Währung',
    meta: { class: { th: 'px-3 py-2 text-left', td: 'px-3 py-2 text-foreground' } },
  },
  {
    accessorKey: 'confirmed_fee',
    header: 'Honorar',
    meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
  },
  {
    accessorKey: 'paid',
    header: 'Bezahlt',
    meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
  },
  {
    accessorKey: 'outstanding',
    header: 'Offen',
    meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
  },
]

const monthRows = computed<LecturerMonthRow[]>(() =>
  props.report.months.flatMap((month): LecturerMonthRow[] => {
    const label = formatMonth(month.month)
    if (!month.currencies.length) {
      return [
        {
          id: `${month.month}:empty`,
          monthLabel: label,
          sessions: month.sessions,
          teaching_minutes: month.teaching_minutes,
          currency: null,
          confirmed_fee: null,
          paid: null,
          outstanding: null,
        },
      ]
    }
    return month.currencies.map((entry) => ({
      id: `${month.month}:${entry.currency}`,
      monthLabel: label,
      sessions: month.sessions,
      teaching_minutes: month.teaching_minutes,
      currency: entry.currency,
      confirmed_fee: money(entry.confirmed_fee, entry.currency),
      paid: money(entry.paid, entry.currency),
      outstanding: money(entry.outstanding, entry.currency),
    }))
  }),
)

const tableUi = {
  root: 'w-full min-w-0 overflow-x-auto rounded-2xl border border-hairline bg-card shadow-2xs',
  base: 'w-full border-collapse text-left text-sm tabular-nums',
  thead: 'bg-surface-muted/60',
  tbody: 'divide-y divide-hairline [&>tr]:transition-colors [&>tr:hover]:bg-surface-muted/40',
  th: 'px-3 py-2 font-display text-xs font-semibold tracking-wider text-muted-foreground uppercase',
  td: 'px-3 py-2 text-sm text-foreground',
}
</script>

<template>
  <div class="space-y-4">
    <section
      v-for="entry in report.totals.currencies"
      :key="entry.currency"
      class="space-y-2"
      :aria-label="'Honorare ' + entry.currency"
    >
      <h3 class="font-display font-semibold tracking-tight">Honorare · {{ entry.currency }}</h3>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <FinanceKpi label="Bestätigt" :value="money(entry.confirmed_fee, entry.currency)" tone="blue" />
        <FinanceKpi label="Berechnet" :value="money(entry.invoiced, entry.currency)" tone="yellow" />
        <FinanceKpi label="Bezahlt" :value="money(entry.paid, entry.currency)" tone="mint" />
        <FinanceKpi label="Offen" :value="money(entry.outstanding, entry.currency)" tone="peach" />
        <FinanceKpi
          v-if="entry.gross !== null"
          label="Auftragswert"
          :value="money(entry.gross, entry.currency)"
          :hint="entry.missing_gross ? `Fehlende Auftragswerte (${entry.missing_gross})` : undefined"
          tone="lilac"
        />
        <FinanceKpi
          v-if="entry.gross !== null"
          label="Plattformanteil"
          :value="entry.platform !== null ? money(entry.platform, entry.currency) : '–'"
          tone="pink"
        />
      </div>
    </section>
    <UCard v-if="currencies.length" :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'space-y-3' }">
      <div class="flex flex-wrap items-end justify-between gap-3">
        <h3 class="font-display text-base font-semibold tracking-tight">Monatsverlauf · {{ currency }}</h3>
        <label v-if="currencies.length > 1" class="grid gap-1 text-sm font-medium">
          Währung
          <USelect
            aria-label="Währung"
            :items="currencyItems"
            value-key="value"
            label-key="label"
            :model-value="currency"
            @update:model-value="chosen = fromSelectValue($event)"
          />
        </label>
      </div>
      <FinanceLineChart
        :label="'Honorarverlauf in ' + currency"
        :labels="labels"
        :series="trend"
        :format="fmt"
      />
    </UCard>
    <PortalDisclosure label="Monatsübersicht">
      <UTable
        :data="monthRows"
        :columns="monthColumns"
        caption="Monatsübersicht"
        :get-row-id="(row) => row.id"
        :ui="tableUi"
      >
        <template #currency-cell="{ row }">
          <span v-if="row.original.currency">{{ row.original.currency }}</span>
          <span v-else class="text-muted-foreground">Keine Honorare</span>
        </template>
        <template #confirmed_fee-cell="{ row }">{{ row.original.confirmed_fee ?? '–' }}</template>
        <template #paid-cell="{ row }">{{ row.original.paid ?? '–' }}</template>
        <template #outstanding-cell="{ row }">{{ row.original.outstanding ?? '–' }}</template>
        <template #empty>Keine Honorare</template>
      </UTable>
    </PortalDisclosure>
    <PortalDisclosure label="Berechnungsgrundlage">
      <p class="space-y-1 text-sm text-muted-foreground">
        Grundlagen: Honorare zählen im Monat der Termine, Beträge werden je Währung ohne Umrechnung
        ausgewiesen. „Berechnet“ sind eingereichte Rechnungen, „Bezahlt“ erfasste Zahlungen abzüglich
        Rückzahlungen, „Offen“ die Differenz zum bestätigten Honorar. Zeitzone {{ report.time_zone }}.
        <template v-if="report.can_gross"
          >Auftragswert und Plattformanteil stammen aus den hinterlegten Auftragspreisen.</template
        >
      </p>
    </PortalDisclosure>
  </div>
</template>
