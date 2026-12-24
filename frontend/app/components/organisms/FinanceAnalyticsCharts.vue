<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { computed, ref, watch } from 'vue'
import { money } from '~/lib/finance'
import { deltaTone, formatDeltaPercent, summarizeAnalyticsSeries } from '~/lib/finance-analytics-metrics'
import { cumulative, monthLabel, sumKnown, type ChartSeries, type DonutSlice } from '~/lib/finance-charts'
import type { AnalyticsCurrency, AnalyticsReport } from '~/lib/finance-report-schema'
import type { FinanceScope } from '~/lib/finance-routes'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import { portalCardClass, type Tone } from '~/lib/tones'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import PortalToggleGroup from '~/components/atoms/PortalToggleGroup.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'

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

const analyticsSummary = computed(() =>
  summarizeAnalyticsSeries(props.months, props.currency, {
    preferNetForHourlyRate: props.scope === 'personal',
  }),
)

const selectedMonthIndex = ref<number | null>(null)
watch(
  () => props.months.length,
  (len) => {
    if (selectedMonthIndex.value !== null && selectedMonthIndex.value >= len) {
      selectedMonthIndex.value = null
    }
  },
)

const selectedMonth = computed(() =>
  selectedMonthIndex.value !== null ? props.months[selectedMonthIndex.value] : undefined,
)

const drilldownChips = computed<ActiveFilterChip[]>(() => {
  const chips: ActiveFilterChip[] = []
  if (selectedMonth.value) {
    chips.push({ key: 'month', label: `Monat: ${monthLabel(selectedMonth.value.month)}` })
  }
  if (phase.value !== 'all') {
    const label = phase.value === 'past' ? 'Bisher' : phase.value === 'future' ? 'Geplant' : 'Offen'
    chips.push({ key: 'phase', label: `Phase: ${label}` })
  }
  return chips
})

function onRemoveChip(key: string) {
  if (key === 'month') selectedMonthIndex.value = null
  if (key === 'phase') phase.value = 'all'
}

function onResetDrilldown() {
  selectedMonthIndex.value = null
  phase.value = 'all'
}

function onSelectMonthIndex(index: number) {
  selectedMonthIndex.value = selectedMonthIndex.value === index ? null : index
}

function onSelectPhaseSlice(_index: number, slice: DonutSlice) {
  if (slice.label.startsWith('Bisher')) phase.value = phase.value === 'past' ? 'all' : 'past'
  else if (slice.label.startsWith('Geplant')) phase.value = phase.value === 'future' ? 'all' : 'future'
  else if (slice.label.startsWith('Offen') && hasOpenPositions.value) {
    phase.value = phase.value === 'open' ? 'all' : 'open'
  }
}

const kpiCards = computed(() => {
  const summary = analyticsSummary.value
  const volMom = formatDeltaPercent(summary.momVolume)
  const volYoy = formatDeltaPercent(summary.yoyVolume)
  const marginMom = formatDeltaPercent(summary.momMargin)
  const cards: {
    label: string
    value: string
    tone: Tone
    delta?: string
    deltaTone?: Tone
    hint?: string
  }[] = [
    {
      label: primaryKpiLabel.value,
      value: primaryKpiValue.value,
      tone: 'blue',
      delta: volMom ? `MoM ${volMom}` : volYoy ? `YoY ${volYoy}` : undefined,
      deltaTone: volMom ? deltaTone(summary.momVolume) : volYoy ? deltaTone(summary.yoyVolume) : undefined,
      hint: volMom && volYoy ? `Vorjahr (YoY): ${volYoy}` : undefined,
    },
  ]
  if (props.scope === 'company') {
    if (hasPastGross.value)
      cards.push({ label: 'Auftragswert bisher', value: fmt(totals.value.pastGross), tone: 'mint' })
    if (hasFutureGross.value)
      cards.push({ label: 'Auftragswert geplant', value: fmt(totals.value.futureGross), tone: 'yellow' })
    if (hasCustomerCash.value)
      cards.push({
        label: 'Kundenzahlungen',
        value: fmt(totals.value.customerCash),
        tone: 'lilac',
        delta:
          summary.ratios.collectionRatePercent !== null
            ? `Quote ${summary.ratios.collectionRatePercent} %`
            : undefined,
        deltaTone:
          summary.ratios.collectionRatePercent !== null && summary.ratios.collectionRatePercent >= 80
            ? 'mint'
            : 'yellow',
      })
  } else {
    if (hasPastNet.value || props.scope === 'personal')
      cards.push({
        label: 'Honorar bisher',
        value: fmt(totals.value.fee),
        tone: 'mint',
        delta:
          summary.ratios.payoutRatioPercent !== null
            ? `Auszahlung ${summary.ratios.payoutRatioPercent} %`
            : undefined,
        deltaTone: 'blue',
      })
    if (hasFutureNet.value || props.scope === 'personal')
      cards.push({ label: 'Honorar geplant', value: fmt(totals.value.planned), tone: 'yellow' })
    if (props.scope === 'staff' && !hasPastNet.value && hasPastGross.value) {
      cards.push({ label: 'Auftragswert bisher', value: fmt(totals.value.pastGross), tone: 'mint' })
    }
    if (props.scope === 'staff' && !hasFutureNet.value && hasFutureGross.value) {
      cards.push({ label: 'Auftragswert geplant', value: fmt(totals.value.futureGross), tone: 'yellow' })
    }
    if (hasMargin.value)
      cards.push({
        label: 'Bekannte Marge',
        value: fmt(totals.value.margin),
        tone: 'lilac',
        delta:
          summary.ratios.marginPercent !== null
            ? `${summary.ratios.marginPercent} %`
            : marginMom
              ? `MoM ${marginMom}`
              : undefined,
        deltaTone: marginMom ? deltaTone(summary.momMargin) : 'lilac',
        hint: marginMom && summary.ratios.marginPercent !== null ? `MoM: ${marginMom}` : undefined,
      })
  }
  if (summary.ratios.netCashflow !== null && props.scope === 'staff') {
    cards.push({
      label: 'Netto-Cashflow',
      value: fmt(summary.ratios.netCashflow),
      tone: summary.ratios.netCashflow >= 0 ? 'mint' : 'pink',
      hint: 'Kundenzahlungen minus Honorarzahlungen',
    })
  }
  if (summary.ratios.avgHourlyRate !== null) {
    cards.push({
      label: props.scope === 'personal' ? 'Ø Stundensatz (netto)' : 'Ø Stundensatz',
      value: `${fmt(summary.ratios.avgHourlyRate)}/Std.`,
      tone: 'sky',
      hint: `${summary.totalHours.toLocaleString('de-DE', { maximumFractionDigits: 1 })} Std. gesamt`,
    })
  }
  return cards
})

function cellValue(value: number | null | undefined, formatter: (v: number) => string): string {
  return typeof value === 'number' && Number.isFinite(value) ? formatter(value) : '–'
}

interface AnalyticsTableRow {
  id: string
  month: string
  values: Record<string, string>
}

const metricItems = computed(() => metricKeys.value.map((key) => selectItem(allMetrics[key], key)))

function onMetricChange(value: unknown) {
  const next = fromSelectValue(value)
  if (next in allMetrics) metric.value = next as Metric
}

const tableUi = {
  root: 'w-full min-w-0 overflow-x-auto rounded-2xl border border-hairline bg-card shadow-2xs',
  base: 'w-full border-collapse text-left text-sm tabular-nums',
  thead: 'bg-surface-muted/60',
  tbody: 'divide-y divide-hairline [&>tr]:transition-colors [&>tr:hover]:bg-surface-muted/40',
  th: 'px-3 py-2 font-display text-xs font-semibold tracking-wider text-muted-foreground uppercase',
  td: 'px-3 py-2 text-sm text-foreground',
}

function seriesColumns(entries: ChartSeries[]): TableColumn<AnalyticsTableRow>[] {
  return [
    {
      accessorKey: 'month',
      header: 'Monat',
      meta: { class: { th: 'px-3 py-2 text-left', td: 'px-3 py-2 font-medium text-foreground' } },
    },
    ...entries.map((entry): TableColumn<AnalyticsTableRow> => ({
      id: entry.key,
      header: entry.label,
      cell: ({ row }) => row.original.values[entry.key] ?? '–',
      meta: { class: { th: 'px-3 py-2 text-right', td: 'px-3 py-2 text-right text-foreground' } },
    })),
  ]
}

function seriesRows(entries: ChartSeries[], formatter: (v: number) => string): AnalyticsTableRow[] {
  return labels.value.map((label, rowIndex) => {
    const values: Record<string, string> = {}
    for (const entry of entries) {
      values[entry.key] = cellValue(entry.values[rowIndex], formatter)
    }
    return {
      id: props.months[rowIndex]?.month ?? String(rowIndex),
      month: label,
      values,
    }
  })
}

const activityColumns = computed(() => seriesColumns(activity.value))
const activityRows = computed(() => seriesRows(activity.value, activityFormat.value))
const moneyColumns = computed(() => seriesColumns(moneySeries.value))
const moneyRows = computed(() => seriesRows(moneySeries.value, fmt))
const paymentsColumns = computed(() => seriesColumns(payments.value))
const paymentsRows = computed(() => seriesRows(payments.value, fmt))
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
        :delta="card.delta"
        :delta-tone="card.deltaTone"
        :hint="card.hint"
      />
    </div>
    <ActiveFilterChips
      :chips="drilldownChips"
      aria-label="Aktive Diagrammauswahl"
      @remove="onRemoveChip"
      @reset="onResetDrilldown"
    />
    <UCard
      v-if="selectedMonth"
      :class="portalCardClass({ accent: 'sky' })"
      :ui="{ body: 'space-y-2 p-4 text-sm' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <strong class="font-display font-semibold">
          Monatsdetails · {{ monthLabel(selectedMonth.month) }}
        </strong>
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          @click="selectedMonthIndex = null"
        >
          Schließen
        </UButton>
      </div>
      <div class="flex flex-wrap gap-x-5 gap-y-1 tabular-nums text-muted-foreground">
        <span>Aufträge: {{ selectedMonth.past_assignments + selectedMonth.future_assignments }}</span>
        <span>
          Stunden: {{ fmtHours(toHours(selectedMonth.past_minutes + selectedMonth.future_minutes)) }}
        </span>
        <span v-if="amount(selectedMonth, 'past_gross') !== null">
          Brutto bisher: {{ fmt(amount(selectedMonth, 'past_gross')!) }}
        </span>
        <span v-if="amount(selectedMonth, 'past_net') !== null">
          Honorar bisher: {{ fmt(amount(selectedMonth, 'past_net')!) }}
        </span>
        <span v-if="amount(selectedMonth, 'known_platform_margin') !== null">
          Marge: {{ fmt(amount(selectedMonth, 'known_platform_margin')!) }}
        </span>
      </div>
    </UCard>
    <div class="grid gap-4 lg:grid-cols-3">
      <UCard :class="['lg:col-span-2', portalCardClass({ accent: 'blue' })]" :ui="{ body: 'space-y-3' }">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display text-base font-semibold tracking-tight">Aktivität je Monat</h3>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-table-2"
            class="rounded-full"
            :aria-pressed="showActivityTable"
            @click="showActivityTable = !showActivityTable"
          >
            {{ showActivityTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
          </UButton>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <PortalToggleGroup
            :model-value="activityMode"
            :items="activityModeChoices"
            label="Aktivitätseinheit"
            @update:model-value="onActivityModeChange"
          />
          <PortalToggleGroup
            :model-value="phase"
            :items="phaseChoices"
            label="Phase filtern"
            @update:model-value="onPhaseChange"
          />
        </div>
        <p v-if="activityMode === 'hours' && phase === 'open'" class="text-sm text-muted-foreground">
          Für offene Stellen sind keine Unterrichtsstunden hinterlegt.
        </p>
        <UTable
          v-else-if="showActivityTable"
          :data="activityRows"
          :columns="activityColumns"
          caption="Aktivität je Monat"
          :get-row-id="(row) => row.id"
          :ui="tableUi"
        >
          <template #empty>Keine Einträge</template>
        </UTable>
        <FinanceBarChart
          v-else
          :label="activityMode === 'hours' ? 'Unterrichtsstunden je Monat' : 'Aufträge je Monat'"
          :labels="labels"
          :series="activity"
          :format="activityFormat"
          @select-index="onSelectMonthIndex"
        />
      </UCard>
      <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'space-y-3' }">
        <h3 class="font-display text-base font-semibold tracking-tight">Unterrichtszeit</h3>
        <FinanceDonut
          v-if="donutEntries.length"
          label="Unterrichtszeit bisher und geplant"
          :entries="donutEntries"
          :format="activityMode === 'hours' ? fmtHours : undefined"
          @select-slice="onSelectPhaseSlice"
        />
        <p v-else class="text-sm text-muted-foreground">Keine Unterrichtszeit für diese Phase.</p>
        <p class="text-xs text-muted-foreground">
          {{ activityMode === 'hours' ? 'Stunden im Berichtszeitraum' : 'Minuten im Berichtszeitraum' }}
        </p>
      </UCard>
    </div>
    <div class="grid gap-4 lg:grid-cols-3">
      <UCard
        v-if="hasComparison"
        :class="['lg:col-span-2', portalCardClass({ accent: 'yellow' })]"
        :ui="{ body: 'space-y-3' }"
      >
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
          @select-index="onSelectMonthIndex"
        />
      </UCard>
      <UCard
        :class="[!hasComparison ? 'lg:col-span-3' : '', portalCardClass({ accent: 'peach' })]"
        :ui="{ body: 'space-y-3' }"
      >
        <h3 class="font-display text-base font-semibold tracking-tight">
          Zahlungsstatus &amp; Pipeline-Verteilung
        </h3>
        <FinanceDonut
          v-if="statusPipelineDonut.entries.length"
          label="Zahlungsstatus und Pipeline-Verteilung"
          :entries="statusPipelineDonut.entries"
          :format="statusPipelineDonut.isMoney ? fmt : fmtCount"
          @select-slice="onSelectPhaseSlice"
        />
        <FinanceDonut
          v-else-if="pipelineEntries.length"
          label="Pipeline-Verteilung"
          :entries="pipelineEntries"
          :format="fmtCount"
          @select-slice="onSelectPhaseSlice"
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
      </UCard>
    </div>
    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'space-y-3' }">
      <div class="flex flex-wrap items-end justify-between gap-3">
        <h3 class="font-display text-base font-semibold tracking-tight">Geldverlauf · {{ currency }}</h3>
        <div class="flex flex-wrap items-end gap-3 text-sm">
          <label class="grid gap-1 font-medium">
            Kennzahl
            <USelect
              aria-label="Kennzahl"
              :items="metricItems"
              value-key="value"
              label-key="label"
              :model-value="metric"
              @update:model-value="onMetricChange"
            />
          </label>
          <UCheckbox v-model="running" label="Kumuliert" />
          <UButton
            v-if="hasMoney"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-table-2"
            class="rounded-full"
            :aria-pressed="showMoneyTable"
            @click="showMoneyTable = !showMoneyTable"
          >
            {{ showMoneyTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
          </UButton>
        </div>
      </div>
      <UTable
        v-if="hasMoney && showMoneyTable"
        :data="moneyRows"
        :columns="moneyColumns"
        :caption="allMetrics[metric]"
        :get-row-id="(row) => row.id"
        :ui="tableUi"
      >
        <template #empty>Keine Einträge</template>
      </UTable>
      <FinanceLineChart
        v-else-if="hasMoney"
        :label="allMetrics[metric]"
        :labels="labels"
        :series="moneySeries"
        :format="fmt"
        @select-index="onSelectMonthIndex"
      />
      <p v-else class="text-sm text-muted-foreground">Keine Beträge in {{ currency }} für diese Kennzahl.</p>
    </UCard>
    <UCard v-if="hasPayments" :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'space-y-3' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-base font-semibold tracking-tight">Zahlungen · {{ currency }}</h3>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-table-2"
          class="rounded-full"
          :aria-pressed="showPaymentsTable"
          @click="showPaymentsTable = !showPaymentsTable"
        >
          {{ showPaymentsTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
        </UButton>
      </div>
      <UTable
        v-if="showPaymentsTable"
        :data="paymentsRows"
        :columns="paymentsColumns"
        caption="Zahlungen je Monat"
        :get-row-id="(row) => row.id"
        :ui="tableUi"
      >
        <template #empty>Keine Einträge</template>
      </UTable>
      <FinanceBarChart
        v-else
        label="Zahlungen je Monat"
        :labels="labels"
        :series="payments"
        :format="fmt"
        @select-index="onSelectMonthIndex"
      />
    </UCard>
  </div>
</template>
