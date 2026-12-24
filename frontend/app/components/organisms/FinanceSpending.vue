<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue'
import { companySpending } from '~/lib/finance-reports'
import { financeError, money, type FinanceError } from '~/lib/finance'
import { saveBlob } from '~/lib/document-download'
import { csvText } from '~/lib/finance-csv'
import type { FinanceRequest } from '~/lib/finance-routes'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import { monthLabel } from '~/lib/finance-charts'
import ExportButton from '~/components/atoms/ExportButton.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ request: FinanceRequest; exportsOnly: boolean }>()
const busy = ref(false),
  failure = ref<FinanceError>()
const result = shallowRef<Awaited<ReturnType<typeof companySpending>>>()
const chartCurrency = ref('')
const currencies = computed(() => [...new Set(result.value?.rows.map((row) => row.currency) ?? [])])
const activeCurrency = computed(() =>
  currencies.value.includes(chartCurrency.value as never) ? chartCurrency.value : (currencies.value[0] ?? ''),
)
const chartRows = computed(() =>
  (result.value?.rows ?? [])
    .filter((row) => row.currency === activeCurrency.value)
    .sort((a, b) => a.month_start.localeCompare(b.month_start)),
)
const spendSeries = computed(() => [
  {
    key: 'spend',
    label: 'Bestätigte Ausgaben',
    values: chartRows.value.map((row) => Number(row.gross_amount)),
  },
])
async function load(id = '', download = false) {
  if (busy.value || (download && (!props.exportsOnly || !id || id !== result.value?.id))) return
  busy.value = true
  failure.value = undefined
  if (!download) result.value = undefined
  try {
    const response = await companySpending(props.request, id)
    result.value = response
    if (download && response.rows.length) {
      if (!navigator.onLine) throw new Error('offline')
      const data = csvText([
        ['Unternehmen', 'Monat', 'Währung', 'Bestätigte Ausgaben'],
        ...response.rows.map((row) => [
          row.organisation_name,
          row.month_start.slice(0, 7),
          row.currency,
          row.gross_amount,
        ]),
      ])
      saveBlob(new Blob([data], { type: 'text/csv;charset=utf-8' }), 'company-accepted-fees.csv')
    }
  } catch (error) {
    failure.value = financeError(error)
  } finally {
    busy.value = false
  }
}
onMounted(() => void load())
</script>
<template>
  <AsyncState v-if="failure || busy || !result" :state="failure ?? 'loading'" @retry="load()" />
  <Card v-else accent="peach" class="space-y-3 rounded-2xl">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-medium">Bestätigte Ausgaben · 12 Monate</h3>
      <Button variant="ghost" size="sm" @click="load(result.id)">Aktualisieren</Button>
    </div>
    <Select aria-label="Firma für Ausgaben" :model-value="result.id" @update:model-value="load($event)"
      ><option v-for="company in result.companies" :key="company.id" :value="company.id">
        {{ company.name }}
      </option></Select
    >
    <AsyncState v-if="!result.rows.length" state="empty" />
    <template v-else>
      <p class="text-sm text-muted-foreground">{{ result.rows[0]?.time_zone }} · Nach Monat und Währung</p>
      <label v-if="currencies.length > 1" class="grid max-w-40 gap-1 text-sm font-medium"
        >Währung<Select :model-value="activeCurrency" @update:model-value="chartCurrency = $event ?? ''"
          ><option v-for="code in currencies" :key="code" :value="code">{{ code }}</option></Select
        ></label
      >
      <FinanceBarChart
        label="Bestätigte Ausgaben je Monat"
        :labels="chartRows.map((row) => monthLabel(row.month_start))"
        :series="spendSeries"
        :format="(value: number) => money(value, activeCurrency as 'EUR')"
      />
      <ul class="grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-3">
        <li v-for="row in result.rows" :key="row.month_start + row.currency" class="rounded-md bg-muted p-3">
          <p>{{ row.month_start.slice(0, 7) }} · {{ row.claim_count }} Zusagen</p>
          <strong class="tabular-nums">{{ money(row.gross_amount, row.currency) }}</strong>
        </li>
      </ul>
      <ExportButton v-if="exportsOnly" format="csv" @click="load(result.id, true)"
        >Ausgaben als CSV</ExportButton
      >
    </template>
  </Card>
</template>
