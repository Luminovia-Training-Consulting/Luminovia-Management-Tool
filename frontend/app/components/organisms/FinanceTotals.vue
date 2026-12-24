<script setup lang="ts">
import { computed } from 'vue'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { money, type FinanceOverview } from '~/lib/finance'
import { deltaTone, formatDeltaPercent, summarizeOverviewSeries } from '~/lib/finance-analytics-metrics'
import { monthLabel, type ChartSeries, type DonutSlice } from '~/lib/finance-charts'

const props = defineProps<{ overview: FinanceOverview }>()
const emit = defineEmits<{
  selectMonth: [month: string, currency: FinanceOverview['totals'][number]['currency']]
  selectStatus: [status: '' | 'paid' | 'approved', currency: FinanceOverview['totals'][number]['currency']]
}>()
const names = { invoiced: 'In Rechnung gestellt', paid: 'Bezahlt', outstanding: 'Ausstehend' } as const

type CurrencyGroup = FinanceOverview['totals'][number]

function toAmount(raw: string): number {
  const parsed = Number(raw)
  return Number.isFinite(parsed) ? parsed : 0
}

function monthsFor(currency: CurrencyGroup['currency']) {
  return props.overview.months
    .filter((entry) => entry.currency === currency)
    .sort((a, b) => a.month.localeCompare(b.month))
}

function monthlySeries(currency: CurrencyGroup['currency']): ChartSeries[] {
  const rows = monthsFor(currency)
  return [
    { key: 'invoiced', label: 'In Rechnung gestellt', values: rows.map((row) => toAmount(row.invoiced)) },
    { key: 'paid', label: 'Bezahlt', values: rows.map((row) => toAmount(row.paid)) },
    { key: 'outstanding', label: 'Offen', values: rows.map((row) => toAmount(row.outstanding)) },
  ]
}

const currencyViews = computed(() =>
  props.overview.totals.map((group) => {
    const rows = monthsFor(group.currency)
    const summary = summarizeOverviewSeries(props.overview, group.currency)
    const invoicedMom = formatDeltaPercent(summary?.momInvoiced ?? null)
    const invoicedYoy = formatDeltaPercent(summary?.yoyInvoiced ?? null)
    const paidMom = formatDeltaPercent(summary?.momPaid ?? null)
    const paidYoy = formatDeltaPercent(summary?.yoyPaid ?? null)
    const rate =
      summary?.collectionRatePercent !== null && summary?.collectionRatePercent !== undefined
        ? Math.min(100, Math.max(0, Math.round(summary.collectionRatePercent)))
        : 0
    return {
      currency: group.currency,
      group,
      rows,
      labels: rows.map((row) => monthLabel(row.month)),
      series: monthlySeries(group.currency),
      donut: [
        { label: 'Bezahlt', value: toAmount(group.paid) },
        { label: 'Offen', value: toAmount(group.outstanding) },
      ],
      rate,
      hasStatusData: toAmount(group.paid) > 0 || toAmount(group.outstanding) > 0,
      format: (value: number) => money(value, group.currency),
      invoicedDelta: invoicedMom ? `MoM ${invoicedMom}` : invoicedYoy ? `YoY ${invoicedYoy}` : undefined,
      invoicedDeltaTone: invoicedMom
        ? deltaTone(summary?.momInvoiced ?? null)
        : invoicedYoy
          ? deltaTone(summary?.yoyInvoiced ?? null)
          : undefined,
      invoicedHint: invoicedMom && invoicedYoy ? `Vorjahr (YoY): ${invoicedYoy}` : undefined,
      paidDelta: paidMom ? `MoM ${paidMom}` : paidYoy ? `YoY ${paidYoy}` : undefined,
      paidDeltaTone: paidMom
        ? deltaTone(summary?.momPaid ?? null)
        : paidYoy
          ? deltaTone(summary?.yoyPaid ?? null)
          : undefined,
      paidHint: paidMom && paidYoy ? `Vorjahr (YoY): ${paidYoy}` : undefined,
    }
  }),
)

function onMonthSelect(index: number, currency: CurrencyGroup['currency']) {
  const row = monthsFor(currency)[index]
  if (row) emit('selectMonth', row.month, currency)
}

function onSliceSelect(_index: number, slice: DonutSlice, currency: CurrencyGroup['currency']) {
  emit('selectStatus', slice.label === 'Bezahlt' ? 'paid' : 'approved', currency)
}
</script>
<template>
  <section class="space-y-4" aria-label="Gesamtsummen je Währung">
    <Card v-for="entry in currencyViews" :key="entry.currency" accent="yellow" class="rounded-2xl">
      <h3 class="mb-4 text-xs font-semibold tracking-[0.14em] text-muted-foreground uppercase">
        Gesamt · {{ entry.currency }}
      </h3>
      <div class="grid gap-3 md:grid-cols-3">
        <FinanceKpi
          :label="names.invoiced"
          :value="money(entry.group.invoiced, entry.currency)"
          :delta="entry.invoicedDelta"
          :delta-tone="entry.invoicedDeltaTone"
          :hint="entry.invoicedHint"
          tone="blue"
        />
        <FinanceKpi
          :label="names.paid"
          :value="money(entry.group.paid, entry.currency)"
          :delta="entry.paidDelta"
          :delta-tone="entry.paidDeltaTone"
          :hint="entry.paidHint"
          tone="mint"
        />
        <FinanceKpi
          :label="names.outstanding"
          :value="money(entry.group.outstanding, entry.currency)"
          :delta="`Quote ${entry.rate} %`"
          :delta-tone="entry.rate >= 80 ? 'mint' : 'yellow'"
          tone="peach"
        />
      </div>
    </Card>
    <p v-if="overview.totals.length" class="text-xs text-muted-foreground">
      Die Summen berücksichtigen alle Zeiträume und bleiben beim Filtern unverändert.
    </p>
    <div v-for="entry in currencyViews" :key="'charts-' + entry.currency" class="grid gap-4 lg:grid-cols-3">
      <Card v-if="entry.labels.length" accent="blue" class="space-y-3 rounded-2xl lg:col-span-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display text-base font-semibold tracking-tight">
            Monatlicher Rechnungs- &amp; Zahlungsverlauf · {{ entry.currency }}
          </h3>
          <Badge variant="tone" class="tabular-nums">{{ entry.labels.length }} Monate</Badge>
        </div>
        <FinanceBarChart
          :label="`Monatlicher Rechnungs- und Zahlungsverlauf in ${entry.currency}`"
          :labels="entry.labels"
          :series="entry.series"
          :format="entry.format"
          @select-index="onMonthSelect($event, entry.currency)"
        />
      </Card>
      <Card
        v-if="entry.hasStatusData"
        accent="mint"
        class="space-y-3 rounded-2xl"
        :class="!entry.labels.length ? 'lg:col-span-3' : ''"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display text-base font-semibold tracking-tight">
            Zahlungsstatus &amp; Einzugsquote
          </h3>
          <Badge :variant="entry.rate >= 80 ? 'success' : 'warning'" class="tabular-nums">
            {{ entry.rate }} %
          </Badge>
        </div>
        <FinanceDonut
          :label="`Zahlungsstatus in ${entry.currency}`"
          :entries="entry.donut"
          :format="entry.format"
          @select-slice="(index, slice) => onSliceSelect(index, slice, entry.currency)"
        />
        <p class="text-xs text-muted-foreground tabular-nums">
          Einzugsquote ({{ entry.currency }}):
          <strong class="font-semibold text-foreground">{{ entry.rate }} %</strong>
          ({{ money(entry.group.paid, entry.currency) }} von
          {{ money(entry.group.invoiced, entry.currency) }})
        </p>
      </Card>
    </div>
    <Disclosure v-if="overview.months.length" trigger-class="text-sm font-medium" label="Monatsübersicht">
      <ul class="mt-3 divide-y divide-hairline">
        <li
          v-for="group in overview.months"
          :key="group.month + group.currency"
          class="grid gap-2 py-3 text-sm tabular-nums sm:grid-cols-4"
        >
          <strong>{{ group.month.split('-').reverse().join('.') }} · {{ group.currency }}</strong>
          <div v-for="(label, field) in names" :key="field" class="tabular-nums">
            <p class="text-xs text-muted-foreground">{{ label }}</p>
            {{ money(group[field], group.currency) }}
          </div>
        </li>
      </ul>
    </Disclosure>
  </section>
</template>
