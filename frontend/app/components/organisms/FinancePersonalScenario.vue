<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { computed, reactive, ref } from 'vue'
import { validZone } from '../../../shared/courses/instants'
import { money } from '~/lib/finance'
import { personalIncomeScenario, type ChartSeries } from '~/lib/finance-charts'
import { getDateTimeFormatter } from '~/lib/format-cache'
import type { AnalyticsCurrency, AnalyticsReport } from '~/lib/finance-report-schema'
import { portalCardClass } from '~/lib/tones'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'

interface ScenarioTableRow {
  id: string
  month: string
  confirmed: string
  extra: string
  estimate: string
}

const props = defineProps<{
  report: AnalyticsReport
  period: { from: string; through: string }
  currency: AnalyticsCurrency
}>()

const assumptions = reactive<Partial<Record<AnalyticsCurrency, string>>>({})
const showTable = ref(false)

const raw = computed({
  get: () => assumptions[props.currency] ?? '',
  set: (value: string) => {
    assumptions[props.currency] = value
  },
})

const today = computed(() => {
  const zone = props.report.time_zone
  if (!validZone(zone)) return ''
  const parts = getDateTimeFormatter('en-US', {
    timeZone: zone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(Date.now())
  let year = ''
  let month = ''
  let day = ''
  for (const part of parts) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
  }
  return `${year}-${month}-${day}`
})

const scenario = computed(() =>
  personalIncomeScenario({
    months: props.report.months,
    currency: props.currency,
    extraRaw: raw.value,
    periodFrom: props.period.from,
    periodThrough: props.period.through,
    today: today.value,
  }),
)

const fmt = (value: number) => money(value, props.currency)
const fmtOptional = (value: number | null | undefined) =>
  typeof value === 'number' && Number.isFinite(value) ? fmt(value) : '–'

const series = computed<ChartSeries[]>(() => [
  { key: 'confirmed', label: 'Bestätigt', values: scenario.value.confirmed },
  { key: 'extra', label: 'Zusatzannahme', values: scenario.value.extra },
  { key: 'estimate', label: 'Prognose gesamt', values: scenario.value.estimate },
])

const scenarioColumns: TableColumn<ScenarioTableRow>[] = [
  {
    accessorKey: 'month',
    header: 'Monat',
    meta: { class: { th: 'px-3 py-2 text-left', td: 'px-3 py-2 font-medium text-foreground' } },
  },
  {
    accessorKey: 'confirmed',
    header: 'Bestätigt',
    meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
  },
  {
    accessorKey: 'extra',
    header: 'Zusatzannahme',
    meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
  },
  {
    accessorKey: 'estimate',
    header: 'Prognose gesamt',
    meta: {
      class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right font-medium text-foreground' },
    },
  },
]

const scenarioRows = computed<ScenarioTableRow[]>(() =>
  scenario.value.labels.map((label, index) => ({
    id: scenario.value.months[index] ?? String(index),
    month: label,
    confirmed: fmtOptional(scenario.value.confirmed[index]),
    extra: fmtOptional(scenario.value.extra[index]),
    estimate: fmtOptional(scenario.value.estimate[index]),
  })),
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
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'space-y-4' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-semibold tracking-tight">Persönliches Einkommensszenario</h3>
      <UButton
        v-if="scenario.hasForecast"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-table-2"
        class="rounded-full"
        :aria-pressed="showTable"
        @click="showTable = !showTable"
      >
        {{ showTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
      </UButton>
    </div>
    <p class="text-sm text-muted-foreground">
      Lokale Planungshilfe ohne Speicherung oder Übertragung. Die Zusatzannahme gilt nur für vollständige
      zukünftige Monate im gewählten Berichtszeitraum.
    </p>
    <template v-if="scenario.hasForecast">
      <label
        v-if="scenario.hasEligibleMonth"
        for="analytics-personal-scenario"
        class="grid max-w-xs gap-1 text-sm font-medium"
      >
        Zusätzliches monatliches Netto ({{ currency }})
        <UInput
          id="analytics-personal-scenario"
          v-model="raw"
          type="number"
          min="0"
          max="1000000"
          step="0.01"
          inputmode="decimal"
          placeholder="0"
          :aria-invalid="!scenario.valid"
        />
      </label>
      <p v-else class="text-sm text-muted-foreground">
        Im gewählten Zeitraum liegt kein vollständiger zukünftiger Monat.
      </p>
      <UAlert
        v-if="!scenario.valid"
        color="error"
        variant="subtle"
        role="alert"
        description="Bitte einen Betrag zwischen 0 und 1.000.000 mit höchstens zwei Nachkommastellen eingeben."
      />
      <div class="grid gap-3 sm:grid-cols-3">
        <FinanceKpi label="Bestätigt" :value="fmtOptional(scenario.confirmedTotal)" tone="blue" />
        <FinanceKpi label="Zusatzannahme" :value="fmtOptional(scenario.extraTotal)" tone="yellow" />
        <FinanceKpi label="Prognose gesamt" :value="fmtOptional(scenario.estimateTotal)" tone="mint" />
      </div>
      <UTable
        v-if="showTable"
        :data="scenarioRows"
        :columns="scenarioColumns"
        caption="Persönliches Einkommensszenario"
        :get-row-id="(row) => row.id"
        :ui="tableUi"
      >
        <template #empty>Keine Einträge</template>
      </UTable>
      <FinanceLineChart
        v-else
        label="Persönliches Einkommensszenario"
        :labels="scenario.labels"
        :series="series"
        :format="fmt"
      />
    </template>
    <p v-else class="text-sm text-muted-foreground">
      Keine bestätigten zukünftigen Honorare in {{ currency }} im gewählten Zeitraum.
    </p>
  </UCard>
</template>
