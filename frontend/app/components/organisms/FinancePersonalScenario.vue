<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { Table2 } from 'lucide-vue-next'
import { validZone } from '../../../shared/courses/instants'
import { money } from '~/lib/finance'
import { personalIncomeScenario, type ChartSeries } from '~/lib/finance-charts'
import { getDateTimeFormatter } from '~/lib/format-cache'
import type { AnalyticsCurrency, AnalyticsReport } from '~/lib/finance-report-schema'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import DataTable from '~/components/ui/DataTable.vue'
import Input from '~/components/ui/Input.vue'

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
</script>

<template>
  <Card accent="mint" class="space-y-4 rounded-2xl">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-semibold tracking-tight">Persönliches Einkommensszenario</h3>
      <Button
        v-if="scenario.hasForecast"
        variant="outline"
        size="sm"
        shape="pill"
        :aria-pressed="showTable"
        @click="showTable = !showTable"
      >
        <Table2 aria-hidden="true" />{{ showTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
      </Button>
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
        <Input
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
      <Alert v-if="!scenario.valid" tone="destructive" role="alert">
        Bitte einen Betrag zwischen 0 und 1.000.000 mit höchstens zwei Nachkommastellen eingeben.
      </Alert>
      <div class="grid gap-3 sm:grid-cols-3">
        <FinanceKpi label="Bestätigt" :value="fmtOptional(scenario.confirmedTotal)" tone="blue" />
        <FinanceKpi label="Zusatzannahme" :value="fmtOptional(scenario.extraTotal)" tone="yellow" />
        <FinanceKpi label="Prognose gesamt" :value="fmtOptional(scenario.estimateTotal)" tone="mint" />
      </div>
      <DataTable v-if="showTable" caption="Persönliches Einkommensszenario" table-class="tabular-nums">
        <thead>
          <tr>
            <th scope="col" class="px-3 py-2">Monat</th>
            <th scope="col" class="px-3 py-2 text-right">Bestätigt</th>
            <th scope="col" class="px-3 py-2 text-right">Zusatzannahme</th>
            <th scope="col" class="px-3 py-2 text-right">Prognose gesamt</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="(label, index) in scenario.labels"
            :key="scenario.months[index]"
            class="border-t border-hairline"
          >
            <td class="px-3 py-2 font-medium">{{ label }}</td>
            <td class="px-3 py-2 text-right">{{ fmtOptional(scenario.confirmed[index]) }}</td>
            <td class="px-3 py-2 text-right">{{ fmtOptional(scenario.extra[index]) }}</td>
            <td class="px-3 py-2 text-right font-medium">{{ fmtOptional(scenario.estimate[index]) }}</td>
          </tr>
        </tbody>
      </DataTable>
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
  </Card>
</template>
