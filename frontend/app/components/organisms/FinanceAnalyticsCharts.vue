<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Table2 } from 'lucide-vue-next'
import { money } from '~/lib/finance'
import { cumulative, monthLabel, sumKnown, type ChartSeries } from '~/lib/finance-charts'
import type { AnalyticsCurrency, AnalyticsReport } from '~/lib/finance-report-schema'
import type { FinanceScope } from '~/lib/finance-routes'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import DataTable from '~/components/ui/DataTable.vue'
import Select from '~/components/ui/Select.vue'
import ToggleGroup from '~/components/ui/ToggleGroup.vue'

type Month = AnalyticsReport['months'][number]
type ActivityMode = 'assignments' | 'hours'
type PhaseFilter = 'all' | 'past' | 'future' | 'open'

const props = defineProps<{
  months: Month[]
  currency: AnalyticsCurrency
  scope: FinanceScope
}>()

const allMetrics = {
  past_net: 'Honorar bisher',
  future_net: 'Honorar geplant',
  past_gross: 'Auftragswert bisher',
  future_gross: 'Auftragswert geplant',
  known_platform_margin: 'Bekannte Marge',
} as const
type Metric = keyof typeof allMetrics

const amount = (month: Month, key: keyof Month['currencies']['EUR']) =>
  (month.currencies[props.currency]?.[key] as number | null | undefined) ?? null
const hasMetric = (key: keyof Month['currencies']['EUR']) =>
  props.months.some((month) => amount(month, key) !== null)

const hasPastNet = computed(() => hasMetric('past_net'))
const hasFutureNet = computed(() => hasMetric('future_net'))
const hasPastGross = computed(() => hasMetric('past_gross'))
const hasFutureGross = computed(() => hasMetric('future_gross'))
const hasMargin = computed(() => props.scope === 'staff' && hasMetric('known_platform_margin'))
const hasLecturerCash = computed(() => hasMetric('lecturer_cash'))
const hasCustomerCash = computed(() => props.scope !== 'personal' && hasMetric('customer_cash'))
const canSeeGrossAndMargin = computed(
  () => props.scope === 'staff' && (hasPastGross.value || hasFutureGross.value || hasMargin.value),
)

const metricKeys = computed<Metric[]>(() => {
  const keys: Metric[] = []
  if (hasPastNet.value) keys.push('past_net')
  if (hasFutureNet.value) keys.push('future_net')
  if (hasPastGross.value && (props.scope === 'company' || props.scope === 'staff')) keys.push('past_gross')
  if (hasFutureGross.value && (props.scope === 'company' || props.scope === 'staff'))
    keys.push('future_gross')
  if (hasMargin.value) keys.push('known_platform_margin')
  if (!keys.length) {
    return props.scope === 'company' ? ['past_gross', 'future_gross'] : ['past_net', 'future_net']
  }
  return keys
})
const metric = ref<Metric>(props.scope === 'company' ? 'past_gross' : 'past_net')
watch(
  metricKeys,
  (keys) => {
    if (!keys.includes(metric.value)) metric.value = keys[0] ?? 'past_net'
  },
  { immediate: true },
)

const running = ref(false)
const activityMode = ref<ActivityMode>('assignments')
const phase = ref<PhaseFilter>('all')
const showActivityTable = ref(false)
const showMoneyTable = ref(false)
const showPaymentsTable = ref(false)

const hasOpenPositions = computed(() => props.months.some((month) => month.open_positions !== null))
watch(hasOpenPositions, (present) => {
  if (!present && phase.value === 'open') phase.value = 'all'
})

const activityModeChoices = [
  { value: 'assignments', label: 'Aufträge' },
  { value: 'hours', label: 'Unterrichtsstunden' },
] as const

const phaseChoices = computed(() => [
  { value: 'all', label: 'Alle' },
  { value: 'past', label: 'Bisher' },
  { value: 'future', label: 'Geplant' },
  ...(hasOpenPositions.value ? [{ value: 'open', label: 'Offen' }] : []),
])

function onActivityModeChange(value: unknown) {
  if (value === 'assignments' || value === 'hours') activityMode.value = value
}

function onPhaseChange(value: unknown) {
  if (value === 'all' || value === 'past' || value === 'future' || value === 'open') phase.value = value
}

const labels = computed(() => props.months.map((month) => monthLabel(month.month)))
const fmt = (value: number) => money(value, props.currency)
const fmtHours = (value: number) => value.toLocaleString('de-DE', { maximumFractionDigits: 1 }) + ' Std.'
const fmtCount = (value: number) => value.toLocaleString('de-DE', { maximumFractionDigits: 0 })
const toHours = (minutes: number) => Math.round((minutes / 60) * 100) / 100

const activity = computed<ChartSeries[]>(() => {
  const list: ChartSeries[] = []
  if (activityMode.value === 'hours') {
    if (phase.value === 'all' || phase.value === 'past') {
      list.push({
        key: 'past_hours',
        label: 'Bisherige Stunden',
        values: props.months.map((m) => toHours(m.past_minutes)),
      })
    }
    if (phase.value === 'all' || phase.value === 'future') {
      list.push({
        key: 'future_hours',
        label: 'Geplante Stunden',
        values: props.months.map((m) => toHours(m.future_minutes)),
      })
    }
    return list
  }
  if (phase.value === 'all' || phase.value === 'past') {
    list.push({
      key: 'past',
      label: 'Bisherige Aufträge',
      values: props.months.map((m) => m.past_assignments),
    })
  }
  if (phase.value === 'all' || phase.value === 'future') {
    list.push({
      key: 'future',
      label: 'Geplante Aufträge',
      values: props.months.map((m) => m.future_assignments),
    })
  }
  if ((phase.value === 'all' || phase.value === 'open') && hasOpenPositions.value) {
    list.push({
      key: 'open',
      label: 'Offene Stellen',
      values: props.months.map((m) => m.open_positions),
    })
  }
  return list
})

const activityFormat = computed(() => (activityMode.value === 'hours' ? fmtHours : fmtCount))

const donutEntries = computed(() => {
  const entries: { label: string; value: number }[] = []
  if (phase.value === 'all' || phase.value === 'past') {
    const raw = sumKnown(props.months.map((m) => m.past_minutes))
    entries.push({ label: 'Bisher', value: activityMode.value === 'hours' ? toHours(raw) : raw })
  }
  if (phase.value === 'all' || phase.value === 'future') {
    const raw = sumKnown(props.months.map((m) => m.future_minutes))
    entries.push({ label: 'Geplant', value: activityMode.value === 'hours' ? toHours(raw) : raw })
  }
  return entries
})

const moneySeries = computed<ChartSeries[]>(() => {
  const values = props.months.map((month) => amount(month, metric.value))
  return [
    {
      key: metric.value,
      label: allMetrics[metric.value],
      values: running.value ? cumulative(values) : values,
    },
  ]
})

const payments = computed<ChartSeries[]>(() => {
  const list: ChartSeries[] = []
  if (hasLecturerCash.value) {
    list.push({
      key: 'lecturer',
      label: 'Honorarzahlungen',
      values: props.months.map((m) => amount(m, 'lecturer_cash')),
    })
  }
  if (hasCustomerCash.value) {
    list.push({
      key: 'customer',
      label: 'Kundenzahlungen',
      values: props.months.map((m) => amount(m, 'customer_cash')),
    })
  }
  return list
})

const hasPayments = computed(() =>
  payments.value.some((entry) => entry.values.some((value) => value !== null)),
)
const hasMoney = computed(() => moneySeries.value[0]!.values.some((value) => value !== null))

const totals = computed(() => ({
  assignments: sumKnown(
    props.months.map((m) => {
      if (phase.value === 'past') return m.past_assignments
      if (phase.value === 'future') return m.future_assignments
      if (phase.value === 'open') return m.open_positions ?? 0
      return m.past_assignments + m.future_assignments
    }),
  ),
  hours: sumKnown(
    props.months.map((m) => {
      if (phase.value === 'past') return toHours(m.past_minutes)
      if (phase.value === 'future') return toHours(m.future_minutes)
      if (phase.value === 'open') return 0
      return toHours(m.past_minutes + m.future_minutes)
    }),
  ),
  fee: sumKnown(props.months.map((m) => amount(m, 'past_net'))),
  planned: sumKnown(props.months.map((m) => amount(m, 'future_net'))),
  margin: sumKnown(props.months.map((m) => amount(m, 'known_platform_margin'))),
  pastGross: sumKnown(props.months.map((m) => amount(m, 'past_gross'))),
  futureGross: sumKnown(props.months.map((m) => amount(m, 'future_gross'))),
  lecturerCash: sumKnown(props.months.map((m) => amount(m, 'lecturer_cash'))),
  customerCash: sumKnown(props.months.map((m) => amount(m, 'customer_cash'))),
  openPositions: sumKnown(props.months.map((m) => m.open_positions)),
}))

const sumPair = (a: number | null, b: number | null) =>
  a === null && b === null ? null : Math.round(((a ?? 0) + (b ?? 0)) * 100) / 100

const comparisonSeries = computed<ChartSeries[]>(() => {
  if (canSeeGrossAndMargin.value) {
    const list: ChartSeries[] = []
    if (hasPastGross.value || hasFutureGross.value) {
      list.push({
        key: 'gross',
        label: 'Brutto (Auftragswert)',
        values: props.months.map((m) => sumPair(amount(m, 'past_gross'), amount(m, 'future_gross'))),
      })
    }
    if (hasPastNet.value || hasFutureNet.value) {
      list.push({
        key: 'net',
        label: 'Netto (Honorar)',
        values: props.months.map((m) => sumPair(amount(m, 'past_net'), amount(m, 'future_net'))),
      })
    }
    if (hasMargin.value) {
      list.push({
        key: 'margin',
        label: 'Plattformmarge',
        values: props.months.map((m) => amount(m, 'known_platform_margin')),
      })
    }
    return list
  }
  if (props.scope === 'company') {
    const list: ChartSeries[] = []
    if (hasPastGross.value) {
      list.push({
        key: 'past_gross',
        label: 'Auftragswert bisher',
        values: props.months.map((m) => amount(m, 'past_gross')),
      })
    }
    if (hasFutureGross.value) {
      list.push({
        key: 'future_gross',
        label: 'Auftragswert geplant',
        values: props.months.map((m) => amount(m, 'future_gross')),
      })
    }
    if (hasCustomerCash.value) {
      list.push({
        key: 'customer_cash',
        label: 'Kundenzahlungen',
        values: props.months.map((m) => amount(m, 'customer_cash')),
      })
    }
    return list
  }
  const list: ChartSeries[] = []
  if (hasPastNet.value) {
    list.push({
      key: 'past_net',
      label: 'Honorar bisher',
      values: props.months.map((m) => amount(m, 'past_net')),
    })
  }
  if (hasFutureNet.value) {
    list.push({
      key: 'future_net',
      label: 'Honorar geplant',
      values: props.months.map((m) => amount(m, 'future_net')),
    })
  }
  if (hasLecturerCash.value) {
    list.push({
      key: 'lecturer_cash',
      label: 'Honorarzahlungen',
      values: props.months.map((m) => amount(m, 'lecturer_cash')),
    })
  }
  return list
})

const hasComparison = computed(() =>
  comparisonSeries.value.some((entry) => entry.values.some((value) => value !== null && value !== 0)),
)

const statusPipelineDonut = computed(() => {
  const entries: { label: string; value: number }[] = []
  if (canSeeGrossAndMargin.value) {
    const paid = totals.value.customerCash
    const totalGross = totals.value.pastGross + totals.value.futureGross
    const openValue = Math.max(0, Math.round((totalGross - paid) * 100) / 100)
    if (paid > 0) entries.push({ label: 'Eingegangen', value: paid })
    if (openValue > 0) entries.push({ label: 'Offen / Pipeline', value: openValue })
    if (!entries.length) {
      entries.push(
        { label: 'Bisher', value: sumKnown(props.months.map((m) => m.past_assignments)) },
        { label: 'Geplant', value: sumKnown(props.months.map((m) => m.future_assignments)) },
        { label: 'Offen', value: totals.value.openPositions },
      )
    }
    return {
      isMoney: paid > 0 || openValue > 0,
      entries: entries.filter((item) => item.value > 0),
    }
  }
  if (props.scope === 'company') {
    const paid = totals.value.customerCash
    const openValue = Math.max(
      0,
      Math.round((totals.value.pastGross + totals.value.futureGross - paid) * 100) / 100,
    )
    return {
      isMoney: true,
      entries: [
        { label: 'Bezahlt', value: paid },
        { label: 'Offen / Geplant', value: openValue },
      ].filter((item) => item.value > 0),
    }
  }
  const received = totals.value.lecturerCash
  const plannedOrOpen = Math.max(
    0,
    Math.round((totals.value.fee + totals.value.planned - received) * 100) / 100,
  )
  return {
    isMoney: true,
    entries: [
      { label: 'Ausgezahlt', value: received },
      { label: 'Offen / Geplant', value: plannedOrOpen },
    ].filter((item) => item.value > 0),
  }
})

const pipelineEntries = computed(() =>
  [
    { label: 'Bisherige Aufträge', value: sumKnown(props.months.map((m) => m.past_assignments)) },
    { label: 'Geplante Aufträge', value: sumKnown(props.months.map((m) => m.future_assignments)) },
    ...(hasOpenPositions.value ? [{ label: 'Offene Stellen', value: totals.value.openPositions }] : []),
  ].filter((item) => item.value > 0),
)

const primaryKpiLabel = computed(() => {
  if (activityMode.value === 'hours') {
    if (phase.value === 'past') return 'Stunden bisher'
    if (phase.value === 'future') return 'Stunden geplant'
    return 'Unterrichtsstunden gesamt'
  }
  if (phase.value === 'past') return 'Aufträge bisher'
  if (phase.value === 'future') return 'Aufträge geplant'
  if (phase.value === 'open') return 'Offene Stellen'
  return 'Aufträge gesamt'
})

const primaryKpiValue = computed(() =>
  activityMode.value === 'hours' ? fmtHours(totals.value.hours) : fmtCount(totals.value.assignments),
)

const kpiCards = computed(() => {
  const cards: { label: string; value: string; tone: 'blue' | 'mint' | 'yellow' | 'lilac' }[] = [
    { label: primaryKpiLabel.value, value: primaryKpiValue.value, tone: 'blue' },
  ]
  if (props.scope === 'company') {
    if (hasPastGross.value)
      cards.push({ label: 'Auftragswert bisher', value: fmt(totals.value.pastGross), tone: 'mint' })
    if (hasFutureGross.value)
      cards.push({ label: 'Auftragswert geplant', value: fmt(totals.value.futureGross), tone: 'yellow' })
    if (hasCustomerCash.value)
      cards.push({ label: 'Kundenzahlungen', value: fmt(totals.value.customerCash), tone: 'lilac' })
  } else {
    if (hasPastNet.value || props.scope === 'personal')
      cards.push({ label: 'Honorar bisher', value: fmt(totals.value.fee), tone: 'mint' })
    if (hasFutureNet.value || props.scope === 'personal')
      cards.push({ label: 'Honorar geplant', value: fmt(totals.value.planned), tone: 'yellow' })
    if (props.scope === 'staff' && !hasPastNet.value && hasPastGross.value) {
      cards.push({ label: 'Auftragswert bisher', value: fmt(totals.value.pastGross), tone: 'mint' })
    }
    if (props.scope === 'staff' && !hasFutureNet.value && hasFutureGross.value) {
      cards.push({ label: 'Auftragswert geplant', value: fmt(totals.value.futureGross), tone: 'yellow' })
    }
    if (hasMargin.value)
      cards.push({ label: 'Bekannte Marge', value: fmt(totals.value.margin), tone: 'lilac' })
  }
  return cards
})

function cellValue(value: number | null | undefined, formatter: (v: number) => string): string {
  return typeof value === 'number' && Number.isFinite(value) ? formatter(value) : '–'
}
</script>

<template>
  <div class="space-y-4" aria-label="Diagramme">
    <div :class="['grid gap-3', kpiCards.length >= 4 ? 'sm:grid-cols-2 xl:grid-cols-4' : 'sm:grid-cols-3']">
      <FinanceKpi
        v-for="card in kpiCards"
        :key="card.label"
        :label="card.label"
        :value="card.value"
        :tone="card.tone"
      />
    </div>
    <div class="grid gap-4 lg:grid-cols-3">
      <Card accent="blue" class="space-y-3 rounded-2xl lg:col-span-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display text-base font-semibold tracking-tight">Aktivität je Monat</h3>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :aria-pressed="showActivityTable"
            @click="showActivityTable = !showActivityTable"
          >
            <Table2 aria-hidden="true" />{{
              showActivityTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen'
            }}
          </Button>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <ToggleGroup
            :model-value="activityMode"
            :items="activityModeChoices"
            label="Aktivitätseinheit"
            @update:model-value="onActivityModeChange"
          />
          <ToggleGroup
            :model-value="phase"
            :items="phaseChoices"
            label="Phase filtern"
            @update:model-value="onPhaseChange"
          />
        </div>
        <p v-if="activityMode === 'hours' && phase === 'open'" class="text-sm text-muted-foreground">
          Für offene Stellen sind keine Unterrichtsstunden hinterlegt.
        </p>
        <DataTable v-else-if="showActivityTable" caption="Aktivität je Monat" table-class="tabular-nums">
          <thead>
            <tr>
              <th class="px-3 py-2">Monat</th>
              <th v-for="entry in activity" :key="entry.key" class="px-3 py-2 text-right">
                {{ entry.label }}
              </th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="(label, rowIndex) in labels"
              :key="months[rowIndex]!.month"
              class="border-t border-hairline"
            >
              <td class="px-3 py-2 font-medium">{{ label }}</td>
              <td v-for="entry in activity" :key="entry.key" class="px-3 py-2 text-right">
                {{ cellValue(entry.values[rowIndex], activityFormat) }}
              </td>
            </tr>
          </tbody>
        </DataTable>
        <FinanceBarChart
          v-else
          :label="activityMode === 'hours' ? 'Unterrichtsstunden je Monat' : 'Aufträge je Monat'"
          :labels="labels"
          :series="activity"
          :format="activityFormat"
        />
      </Card>
      <Card accent="mint" class="space-y-3 rounded-2xl">
        <h3 class="font-display text-base font-semibold tracking-tight">Unterrichtszeit</h3>
        <FinanceDonut
          v-if="donutEntries.length"
          label="Unterrichtszeit bisher und geplant"
          :entries="donutEntries"
          :format="activityMode === 'hours' ? fmtHours : undefined"
        />
        <p v-else class="text-sm text-muted-foreground">Keine Unterrichtszeit für diese Phase.</p>
        <p class="text-xs text-muted-foreground">
          {{ activityMode === 'hours' ? 'Stunden im Berichtszeitraum' : 'Minuten im Berichtszeitraum' }}
        </p>
      </Card>
    </div>
    <div class="grid gap-4 lg:grid-cols-3">
      <Card v-if="hasComparison" accent="yellow" class="space-y-3 rounded-2xl lg:col-span-2">
        <h3 class="font-display text-base font-semibold tracking-tight">
          {{
            canSeeGrossAndMargin
              ? `Brutto / Netto / Plattformmarge im Vergleich · ${currency}`
              : scope === 'company'
                ? `Auftragswert & Zahlungen · ${currency}`
                : `Honorar & Auszahlungen · ${currency}`
          }}
        </h3>
        <FinanceBarChart
          :label="
            canSeeGrossAndMargin
              ? 'Brutto / Netto / Plattformmarge im Vergleich'
              : 'Vergleich im Berichtszeitraum'
          "
          :labels="labels"
          :series="comparisonSeries"
          :format="fmt"
        />
      </Card>
      <Card accent="peach" class="space-y-3 rounded-2xl" :class="!hasComparison ? 'lg:col-span-3' : ''">
        <h3 class="font-display text-base font-semibold tracking-tight">
          Zahlungsstatus &amp; Pipeline-Verteilung
        </h3>
        <FinanceDonut
          v-if="statusPipelineDonut.entries.length"
          label="Zahlungsstatus und Pipeline-Verteilung"
          :entries="statusPipelineDonut.entries"
          :format="statusPipelineDonut.isMoney ? fmt : fmtCount"
        />
        <FinanceDonut
          v-else-if="pipelineEntries.length"
          label="Pipeline-Verteilung"
          :entries="pipelineEntries"
          :format="fmtCount"
        />
        <p v-else class="text-sm text-muted-foreground">Keine Zahlungs- oder Pipeline-Werte im Zeitraum.</p>
        <div
          v-if="pipelineEntries.length && statusPipelineDonut.entries.length"
          class="border-t border-hairline/70 pt-2"
        >
          <p class="mb-1 text-xs font-medium text-muted-foreground">Auftrags-Pipeline</p>
          <ul class="flex flex-wrap gap-x-3 gap-y-1 text-xs tabular-nums">
            <li v-for="entry in pipelineEntries" :key="entry.label">
              <span class="text-muted-foreground">{{ entry.label }}:</span>
              <strong class="ms-1 font-semibold">{{ fmtCount(entry.value) }}</strong>
            </li>
          </ul>
        </div>
      </Card>
    </div>
    <Card accent="lilac" class="space-y-3 rounded-2xl">
      <div class="flex flex-wrap items-end justify-between gap-3">
        <h3 class="font-display text-base font-semibold tracking-tight">Geldverlauf · {{ currency }}</h3>
        <div class="flex flex-wrap items-end gap-3 text-sm">
          <label class="grid gap-1 font-medium"
            >Kennzahl<Select v-model="metric"
              ><option v-for="key in metricKeys" :key="key" :value="key">
                {{ allMetrics[key] }}
              </option></Select
            ></label
          >
          <Checkbox v-model="running">Kumuliert</Checkbox>
          <Button
            v-if="hasMoney"
            variant="outline"
            size="sm"
            shape="pill"
            :aria-pressed="showMoneyTable"
            @click="showMoneyTable = !showMoneyTable"
          >
            <Table2 aria-hidden="true" />{{
              showMoneyTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen'
            }}
          </Button>
        </div>
      </div>
      <DataTable v-if="hasMoney && showMoneyTable" :caption="allMetrics[metric]" table-class="tabular-nums">
        <thead>
          <tr>
            <th class="px-3 py-2">Monat</th>
            <th class="px-3 py-2 text-right">{{ allMetrics[metric] }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="(label, rowIndex) in labels"
            :key="months[rowIndex]!.month"
            class="border-t border-hairline"
          >
            <td class="px-3 py-2 font-medium">{{ label }}</td>
            <td class="px-3 py-2 text-right">{{ cellValue(moneySeries[0]!.values[rowIndex], fmt) }}</td>
          </tr>
        </tbody>
      </DataTable>
      <FinanceLineChart
        v-else-if="hasMoney"
        :label="allMetrics[metric]"
        :labels="labels"
        :series="moneySeries"
        :format="fmt"
      />
      <p v-else class="text-sm text-muted-foreground">Keine Beträge in {{ currency }} für diese Kennzahl.</p>
    </Card>
    <Card v-if="hasPayments" accent="peach" class="space-y-3 rounded-2xl">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-base font-semibold tracking-tight">Zahlungen · {{ currency }}</h3>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :aria-pressed="showPaymentsTable"
          @click="showPaymentsTable = !showPaymentsTable"
        >
          <Table2 aria-hidden="true" />{{
            showPaymentsTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen'
          }}
        </Button>
      </div>
      <DataTable v-if="showPaymentsTable" caption="Zahlungen je Monat" table-class="tabular-nums">
        <thead>
          <tr>
            <th class="px-3 py-2">Monat</th>
            <th v-for="entry in payments" :key="entry.key" class="px-3 py-2 text-right">
              {{ entry.label }}
            </th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="(label, rowIndex) in labels"
            :key="months[rowIndex]!.month"
            class="border-t border-hairline"
          >
            <td class="px-3 py-2 font-medium">{{ label }}</td>
            <td v-for="entry in payments" :key="entry.key" class="px-3 py-2 text-right">
              {{ cellValue(entry.values[rowIndex], fmt) }}
            </td>
          </tr>
        </tbody>
      </DataTable>
      <FinanceBarChart v-else label="Zahlungen je Monat" :labels="labels" :series="payments" :format="fmt" />
    </Card>
  </div>
</template>
