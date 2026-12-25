<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, watch } from 'vue'
import { validZone } from '../../../shared/courses/instants'
import { forecastPeriod, type ForecastWindow } from '../../../shared/finance/period'
import { validForecast, financeForecast, exportForecast } from '~/lib/finance-forecast'
import type { FinanceRequest } from '~/lib/finance-routes'
import { financeError, money, type FinanceError } from '~/lib/finance'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import { monthLabel, sumKnown, type ChartSeries } from '~/lib/finance-charts'
const props = defineProps<{
  permissions: readonly string[]
  request: FinanceRequest
  from: string
  until: string
  zone: string
}>()
const windowItems: { label: string; value: ForecastWindow | 'report' }[] = [
  { value: 'report', label: 'Berichtszeitraum' },
  { value: '30', label: '30 Tage' },
  { value: '60', label: '60 Tage' },
  { value: '90', label: '90 Tage' },
  { value: 'currentQuarter', label: 'Aktuelles Quartal' },
  { value: 'quarter', label: 'Nächstes Quartal' },
  { value: 'currentYear', label: 'Aktuelles Jahr' },
  { value: 'nextYear', label: 'Nächstes Jahr' },
  { value: 'year', label: 'Jahr wählen' },
]
const now = new Date()
const year = ref(
  getDateTimeFormatter('en-US', {
    timeZone: validZone(props.zone) ? props.zone : 'UTC',
    year: 'numeric',
  }).format(now),
)
const selected = ref<ForecastWindow | 'report'>(validForecast(props.from, props.until) ? 'report' : '90')
const percentage = ref('0')
const options = computed(() =>
  selected.value === 'report'
    ? { from: props.from, until: props.until }
    : selected.value === 'year' && !/^\d{4}$/.test(year.value)
      ? null
      : forecastPeriod(selected.value, Number(year.value), now, props.zone),
)
const valid = computed(
  () =>
    options.value &&
    validForecast(options.value.from, options.value.until) &&
    /^\d{1,3}$/.test(percentage.value) &&
    Number(percentage.value) <= 100,
)
const busy = ref(false),
  exportBusy = ref(false),
  failure = ref<FinanceError>()
const result = shallowRef<Awaited<ReturnType<typeof financeForecast>>>()
const loadedKey = ref('')
const currentKey = computed(() =>
  options.value ? `${options.value.from}:${options.value.until}:${percentage.value}` : '',
)
const isStale = computed(() =>
  Boolean(result.value && loadedKey.value && loadedKey.value !== currentKey.value),
)
watch([selected, year, percentage], () => {
  failure.value = undefined
})
async function load() {
  if (!valid.value || !options.value || busy.value) return
  const requestKey = currentKey.value
  busy.value = true
  failure.value = undefined
  try {
    const data = await financeForecast(
      props.request,
      options.value,
      Number(percentage.value),
      props.permissions,
      false,
    )
    result.value = data
    loadedKey.value = requestKey
  } catch (error) {
    failure.value = financeError(error)
  } finally {
    busy.value = false
  }
}
async function exportCsv() {
  if (
    !props.permissions.includes('jobs.manage') ||
    !valid.value ||
    !options.value ||
    busy.value ||
    exportBusy.value ||
    isStale.value ||
    !result.value?.months.length
  ) {
    return
  }
  exportBusy.value = true
  failure.value = undefined
  try {
    const data = await financeForecast(
      props.request,
      options.value,
      Number(percentage.value),
      props.permissions,
      true,
    )
    exportForecast(data)
  } catch (error) {
    failure.value = financeError(error)
  } finally {
    exportBusy.value = false
  }
}
onMounted(() => void load())
const chartCurrency = ref('')
const currencies = computed(() => [...new Set(result.value?.months.map((row) => row.currency) ?? [])])
const currencyItems = computed(() => currencies.value.map((code) => ({ label: code, value: code })))
const activeCurrency = computed(() =>
  currencies.value.includes(chartCurrency.value as never)
    ? (chartCurrency.value as (typeof currencies.value)[number])
    : currencies.value[0],
)
const rows = computed(() => result.value?.months.filter((row) => row.currency === activeCurrency.value) ?? [])
const hasUnpricedInternal = computed(
  () =>
    Boolean(result.value?.gross_authorized) &&
    rows.value.some((r) => typeof r.unpriced_internal_count === 'number'),
)
const hasCounts = computed(
  () =>
    result.value?.confirmed_course_count !== undefined ||
    result.value?.confirmed_assignment_count !== undefined ||
    hasUnpricedInternal.value,
)
const chartSeries = computed<ChartSeries[]>(() => {
  const list: ChartSeries[] = [
    {
      key: 'accepted',
      label: 'Bestätigte Honorare',
      values: rows.value.map((r) => r.accepted_lecturer_cost),
    },
  ]
  if (result.value?.pipeline_probability) {
    list.push({
      key: 'pipeline',
      label: 'Potenzielle Honorare',
      values: rows.value.map((r) => r.pipeline_lecturer_cost_known),
    })
  }
  if (result.value?.gross_authorized) {
    list.push({
      key: 'gross',
      label: 'Auftragswert bestätigt',
      values: rows.value.map((r) => r.accepted_gross_known),
    })
  }
  if (result.value?.gross_authorized && result.value.pipeline_probability) {
    list.push({
      key: 'pipeline_gross',
      label: 'Auftragswert potenziell',
      values: rows.value.map((r) => r.pipeline_gross_known),
    })
  }
  return list
})
const marginSeries = computed<ChartSeries[]>(() => {
  if (!result.value?.gross_authorized) return []
  const list: ChartSeries[] = [
    {
      key: 'accepted_margin',
      label: 'Bestätigte Marge',
      values: rows.value.map((r) => r.accepted_margin_known),
    },
  ]
  if (result.value.pipeline_probability) {
    list.push({
      key: 'pipeline_margin',
      label: 'Potenzielle Marge',
      values: rows.value.map((r) => r.pipeline_margin_known ?? null),
    })
  }
  return list
})
const hasMarginChart = computed(() =>
  marginSeries.value.some((entry) => entry.values.some((value) => value !== null)),
)
const totals = computed(() => ({
  fees: sumKnown(rows.value.map((r) => r.accepted_lecturer_cost)),
  gross: sumKnown(rows.value.map((r) => r.accepted_gross_known)),
  margin: sumKnown(rows.value.map((r) => r.accepted_margin_known)),
  pipeline: sumKnown(rows.value.map((r) => r.pipeline_lecturer_cost_known)),
  unpricedInternal: sumKnown(rows.value.map((r) => r.unpriced_internal_count)),
}))
const fmt = (value: number) => money(value, activeCurrency.value as 'EUR')
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'space-y-3' }">
    <h3 class="font-display text-base font-semibold tracking-tight">Umsatzprognose</h3>
    <p class="text-sm text-muted">
      0 % berücksichtigt nur bestätigte Aufträge. Ein höherer Wert gewichtet die noch offenen Stellen.
      Unvollständige Preise bleiben gesondert ausgewiesen.
    </p>
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="load()">
      <label class="grid min-w-0 flex-1 basis-52 gap-1 font-medium"
        >Zeitraum<USelect
          v-model="selected"
          :items="windowItems"
          value-key="value"
          label-key="label"
          :disabled="busy"
      /></label>
      <label class="grid gap-1 font-medium" v-if="selected === 'year'"
        >Jahr<UInput v-model="year" inputmode="numeric" maxlength="4" :disabled="busy"
      /></label>
      <label class="grid gap-1 font-medium"
        >Wahrscheinlichkeit (%)<UInput
          v-model="percentage"
          inputmode="numeric"
          maxlength="3"
          :disabled="busy"
      /></label>
      <div class="flex flex-wrap gap-1" role="group" aria-label="Wahrscheinlichkeit schnell wählen">
        <UButton
          v-for="preset in ['0', '25', '50', '75', '100']"
          :key="preset"
          type="button"
          size="sm"
          class="rounded-full"
          :color="percentage === preset ? 'primary' : 'neutral'"
          :variant="percentage === preset ? 'soft' : 'outline'"
          :aria-pressed="percentage === preset"
          :disabled="busy"
          @click="percentage = preset"
        >
          {{ preset }}%
        </UButton>
      </div>
      <UButton type="submit" class="rounded-full" :disabled="busy || !valid">Prognose laden</UButton>
      <UButton
        v-if="permissions.includes('jobs.manage') && result?.months.length"
        type="button"
        :disabled="busy || exportBusy || isStale || !valid"
        :loading="exportBusy"
        color="primary"
        variant="soft"
        class="rounded-full"
        @click="exportCsv"
        >Prognose als CSV</UButton
      >
    </form>
    <UAlert
      v-if="isStale && valid"
      color="info"
      variant="subtle"
      role="status"
      description="Parameter geändert – bitte „Prognose laden“ wählen, um die Anzeige und den CSV-Export zu aktualisieren."
    />
    <UAlert
      v-if="!valid"
      color="warning"
      variant="subtle"
      role="alert"
      description="Bitte höchstens 367 Tage und einen Prozentwert zwischen 0 und 100 wählen."
    />
    <AsyncState v-if="busy || failure" :state="failure ?? 'loading'" @retry="load()" />
    <template v-else-if="result">
      <p class="text-sm text-muted tabular-nums">
        {{ result.from }} bis {{ result.until }} (exklusiv) · {{ result.time_zone }}
      </p>
      <div v-if="hasCounts" class="grid gap-3 sm:grid-cols-3">
        <FinanceKpi
          v-if="result.confirmed_course_count !== undefined"
          label="Bestätigte Kurse"
          :value="String(result.confirmed_course_count)"
          tone="blue"
        />
        <FinanceKpi
          v-if="result.confirmed_assignment_count !== undefined"
          label="Bestätigte Einsätze"
          :value="String(result.confirmed_assignment_count)"
          tone="mint"
        />
        <FinanceKpi
          v-if="hasUnpricedInternal"
          label="Interne ohne Preis"
          :value="String(totals.unpricedInternal)"
          tone="peach"
        />
      </div>
      <AsyncState v-if="!result.months.length" state="empty" />
      <template v-if="result.months.length">
        <label v-if="currencies.length > 1" class="grid max-w-40 gap-1 text-sm font-medium"
          >Währung<USelect
            :model-value="activeCurrency"
            :items="currencyItems"
            value-key="value"
            label-key="label"
            @update:model-value="chartCurrency = $event ?? ''"
        /></label>
        <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
          <FinanceKpi label="Bestätigte Honorare gesamt" :value="fmt(totals.fees)" tone="mint" />
          <FinanceKpi
            v-if="result.gross_authorized"
            label="Auftragswert gesamt"
            :value="fmt(totals.gross)"
            tone="blue"
          />
          <FinanceKpi
            v-if="result.gross_authorized"
            label="Marge gesamt"
            :value="fmt(totals.margin)"
            tone="lilac"
          />
          <FinanceKpi
            v-if="result.pipeline_probability"
            label="Potenzielle Honorare gesamt"
            :value="fmt(totals.pipeline)"
            tone="yellow"
          />
        </div>
        <div class="space-y-2">
          <h4 class="text-sm font-semibold text-default">Volumen je Monat</h4>
          <FinanceBarChart
            label="Volumen je Monat"
            :labels="rows.map((row) => monthLabel(row.month))"
            :series="chartSeries"
            :format="fmt"
          />
        </div>
        <div v-if="hasMarginChart" class="space-y-2">
          <h4 class="text-sm font-semibold text-default">Marge je Monat</h4>
          <FinanceBarChart
            label="Marge je Monat"
            :labels="rows.map((row) => monthLabel(row.month))"
            :series="marginSeries"
            :format="fmt"
          />
        </div>
      </template>
      <ul class="grid gap-3 md:grid-cols-2">
        <li
          v-for="item in result.months"
          :key="item.month + item.currency"
          class="space-y-1 rounded-xl border border-hairline bg-surface-muted/40 p-3.5 text-sm tabular-nums"
        >
          <strong>{{ item.month.slice(0, 7) }} · {{ item.currency }}</strong>
          <p>Bestätigte Honorare {{ money(item.accepted_lecturer_cost, item.currency) }}</p>
          <p v-if="item.accepted_gross_known !== null">
            Auftragswert {{ money(item.accepted_gross_known, item.currency) }}
          </p>
          <p v-if="item.accepted_margin_known !== null">
            Marge {{ money(item.accepted_margin_known, item.currency) }}
          </p>
          <p v-if="item.unknown_gross_claims">Fehlende Auftragswerte ({{ item.unknown_gross_claims }})</p>
          <template v-if="result.pipeline_probability">
            <p v-if="item.pipeline_lecturer_cost_known !== null">
              Potenzielle Honorare {{ money(item.pipeline_lecturer_cost_known, item.currency) }}
            </p>
            <p v-if="item.pipeline_gross_known !== null">
              Potenzielle Auftragswerte {{ money(item.pipeline_gross_known, item.currency) }}
            </p>
            <p v-if="item.pipeline_margin_known != null">
              Potenzielle Marge {{ money(item.pipeline_margin_known, item.currency) }}
            </p>
            <p v-if="item.pipeline_cost_unknown_positions">
              Unbekannte Honorare ({{ item.pipeline_cost_unknown_positions }})
            </p>
          </template>
        </li>
      </ul></template
    >
  </UCard>
</template>
