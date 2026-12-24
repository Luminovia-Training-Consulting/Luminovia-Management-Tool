<script setup lang="ts">
import { computed } from 'vue'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { exactCents } from '../../../shared/finance/exact-money'
import { money, type FinanceOverview } from '~/lib/finance'
import { monthLabel, type ChartSeries } from '~/lib/finance-charts'

const props = defineProps<{ overview: FinanceOverview }>()
const names = { invoiced: 'In Rechnung gestellt', paid: 'Bezahlt', outstanding: 'Ausstehend' } as const
const tiles = { invoiced: 'tone-blue', paid: 'tone-mint', outstanding: 'tone-peach' } as const

type CurrencyGroup = FinanceOverview['totals'][number]

function toAmount(raw: string): number {
  const parsed = Number(raw)
  return Number.isFinite(parsed) ? parsed : 0
}

function toCents(raw: string): number {
  const parsed = Number(raw)
  if (!Number.isFinite(parsed)) return 0
  return exactCents(parsed) ?? Math.round(parsed * 100)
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

function monthlyLabels(currency: CurrencyGroup['currency']): string[] {
  return monthsFor(currency).map((row) => monthLabel(row.month))
}

function collectionRate(group: CurrencyGroup): number {
  const invoicedCents = toCents(group.invoiced)
  if (invoicedCents <= 0) return 0
  return Math.min(100, Math.max(0, Math.round((toCents(group.paid) / invoicedCents) * 100)))
}

function statusDonutEntries(group: CurrencyGroup) {
  return [
    { label: 'Bezahlt', value: toAmount(group.paid) },
    { label: 'Offen', value: toAmount(group.outstanding) },
  ]
}

const currencyCharts = computed(() =>
  props.overview.totals.map((group) => ({
    currency: group.currency,
    group,
    labels: monthlyLabels(group.currency),
    series: monthlySeries(group.currency),
    donut: statusDonutEntries(group),
    rate: collectionRate(group),
    hasStatusData: toCents(group.paid) > 0 || toCents(group.outstanding) > 0,
    format: (value: number) => money(value, group.currency),
  })),
)
</script>
<template>
  <section class="space-y-4" aria-label="Gesamtsummen je Währung">
    <Card v-for="group in overview.totals" :key="group.currency" accent="yellow" class="rounded-2xl">
      <h3 class="mb-4 text-xs font-semibold tracking-[0.14em] text-muted-foreground uppercase">
        Gesamt · {{ group.currency }}
      </h3>
      <dl class="grid gap-3 md:grid-cols-3">
        <div
          v-for="(label, field) in names"
          :key="field"
          :class="tiles[field]"
          class="rounded-xl border border-tone/25 surface-tone px-4 py-3"
        >
          <dt class="text-sm font-medium text-tone">{{ label }}</dt>
          <dd class="mt-1 font-display text-2xl font-bold tracking-tight tabular-nums wrap-anywhere">
            {{ money(group[field], group.currency) }}
          </dd>
        </div>
      </dl>
    </Card>
    <p v-if="overview.totals.length" class="text-xs text-muted-foreground">
      Die Summen berücksichtigen alle Zeiträume und bleiben beim Filtern unverändert.
    </p>
    <div v-for="entry in currencyCharts" :key="'charts-' + entry.currency" class="grid gap-4 lg:grid-cols-3">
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
