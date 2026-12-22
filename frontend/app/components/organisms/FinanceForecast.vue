<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { DateTime } from 'luxon'
import { forecastPeriod, type ForecastWindow } from '../../../shared/finance/period'
import { validForecast, financeForecast, exportForecast } from '~/lib/finance-forecast'
import type { FinanceRequest } from '~/lib/finance-routes'
import { financeError, money, type FinanceError } from '~/lib/finance'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{
  permissions: readonly string[]
  request: FinanceRequest
  from: string
  until: string
  zone: string
}>()
const windows = {
  report: 'Berichtszeitraum',
  '30': '30 Tage',
  '60': '60 Tage',
  '90': '90 Tage',
  currentQuarter: 'Aktuelles Quartal',
  quarter: 'Nächstes Quartal',
  currentYear: 'Aktuelles Jahr',
  nextYear: 'Nächstes Jahr',
  year: 'Jahr wählen',
}
const now = DateTime.now().setZone(props.zone),
  year = ref(String(now.year))
const selected = ref<ForecastWindow | 'report'>(validForecast(props.from, props.until) ? 'report' : '90')
const percentage = ref('0')
const options = computed(() =>
  selected.value === 'report'
    ? { from: props.from, until: props.until }
    : selected.value === 'year' && !/^\d{4}$/.test(year.value)
      ? null
      : forecastPeriod(selected.value, Number(year.value), now),
)
const valid = computed(
  () =>
    options.value &&
    validForecast(options.value.from, options.value.until) &&
    /^\d{1,3}$/.test(percentage.value) &&
    Number(percentage.value) <= 100,
)
const busy = ref(false),
  failure = ref<FinanceError>()
const result = shallowRef<Awaited<ReturnType<typeof financeForecast>>>()
watch([selected, year, percentage], () => {
  result.value = undefined
  failure.value = undefined
})
async function load(exporting = false) {
  if (!valid.value || !options.value || busy.value) return
  busy.value = true
  failure.value = undefined
  result.value = undefined
  try {
    const data = await financeForecast(
      props.request,
      options.value,
      Number(percentage.value),
      props.permissions,
      exporting,
    )
    if (exporting) exportForecast(data)
    result.value = data
  } catch (error) {
    failure.value = financeError(error)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <Card accent="mint" class="space-y-3 rounded-2xl">
    <h3 class="font-display text-base font-semibold tracking-tight">Umsatzprognose</h3>
    <p class="text-sm text-muted-foreground">
      0 % berücksichtigt nur bestätigte Aufträge. Ein höherer Wert gewichtet die noch offenen Stellen.
      Unvollständige Preise bleiben gesondert ausgewiesen.
    </p>
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="load()">
      <label class="grid min-w-0 flex-1 basis-52 gap-1 font-medium"
        >Zeitraum<Select v-model="selected" :disabled="busy"
          ><option v-for="(label, key) in windows" :value="key" :key="key">{{ label }}</option></Select
        ></label
      >
      <label class="grid gap-1 font-medium" v-if="selected === 'year'"
        >Jahr<Input v-model="year" inputmode="numeric" maxlength="4" :disabled="busy"
      /></label>
      <label class="grid gap-1 font-medium"
        >Wahrscheinlichkeit (%)<Input v-model="percentage" inputmode="numeric" maxlength="3" :disabled="busy"
      /></label>
      <Button type="submit" shape="pill" :disabled="busy || !valid">Prognose laden</Button>
      <Button
        v-if="permissions.includes('jobs.manage') && result?.months.length"
        :disabled="busy"
        variant="tinted"
        shape="pill"
        @click="load(true)"
        >Prognose als CSV</Button
      >
    </form>
    <Alert v-if="!valid" tone="warning" role="alert">
      Bitte höchstens 367 Tage und einen Prozentwert zwischen 0 und 100 wählen.
    </Alert>
    <AsyncState v-if="busy || failure" :state="failure ?? 'loading'" @retry="load()" />
    <template v-else-if="result">
      <p class="text-sm text-muted-foreground tabular-nums">
        {{ result.from }} bis {{ result.until }} (exklusiv) · {{ result.time_zone }}
      </p>
      <AsyncState v-if="!result.months.length" state="empty" />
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
  </Card>
</template>
