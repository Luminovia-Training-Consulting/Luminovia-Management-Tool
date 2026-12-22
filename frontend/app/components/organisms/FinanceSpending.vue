<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { companySpending } from '~/lib/finance-reports'
import { financeError, money, type FinanceError } from '~/lib/finance'
import { saveBlob } from '~/lib/document-download'
import { csvText } from '~/lib/finance-csv'
import type { FinanceRequest } from '~/lib/finance-routes'
import ExportButton from '~/components/atoms/ExportButton.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ request: FinanceRequest; exportsOnly: boolean }>()
const busy = ref(false),
  failure = ref<FinanceError>()
const result = shallowRef<Awaited<ReturnType<typeof companySpending>>>()
async function load(id = '', download = false) {
  if (busy.value || (download && (!props.exportsOnly || !id || id !== result.value?.id))) return
  busy.value = true
  failure.value = undefined
  result.value = undefined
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
</script>
<template>
  <AsyncState v-if="failure || busy" :state="failure ?? 'loading'" @retry="load()" />
  <Button v-else-if="!result" variant="outline" @click="load()">Bestätigte Ausgaben anzeigen</Button>
  <Card v-else accent="peach" class="space-y-3 rounded-2xl">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-medium">Bestätigte Ausgaben · 12 Monate</h3>
      <Button variant="ghost" @click="result = undefined">Schließen</Button>
    </div>
    <Select aria-label="Firma für Ausgaben" :model-value="result.id" @update:model-value="load($event)"
      ><option v-for="company in result.companies" :key="company.id" :value="company.id">
        {{ company.name }}
      </option></Select
    >
    <AsyncState v-if="!result.rows.length" state="empty" />
    <template v-else>
      <p class="text-sm text-muted-foreground">{{ result.rows[0]?.time_zone }} · Nach Monat und Währung</p>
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
