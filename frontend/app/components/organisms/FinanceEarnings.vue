<script setup lang="ts">
import { FilePlus2 } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import { computed, ref } from 'vue'
import { money, type FinanceError } from '~/lib/finance'
import { earningStatus, financeTime, type Earning } from '~/lib/finance-details'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import { earningTrend, monthLabel } from '~/lib/finance-charts'
import ExportButton from '~/components/atoms/ExportButton.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{
  rows: Earning[]
  staff: boolean
  linked: boolean
  failure?: FinanceError
  loading: boolean
}>()
defineEmits<{ reconcile: [row: Earning]; retry: []; clear: []; series: [claim: string] }>()
const limit = ref(25)
const currencies = computed(() => [...new Set(props.rows.map((row) => row.currency))])
const chosenCurrency = ref('')
const trendCurrency = computed<Earning['currency']>(() =>
  currencies.value.includes(chosenCurrency.value as Earning['currency'])
    ? (chosenCurrency.value as Earning['currency'])
    : (currencies.value[0] ?? 'EUR'),
)
const trend = computed(() => earningTrend(props.rows, trendCurrency.value))
const trendSeries = computed(() => [
  { key: 'all', label: 'Honorare gesamt', values: trend.value.all },
  { key: 'paid', label: 'Bezahlt', values: trend.value.paid },
])
function canSubmitInvoice(row: Earning) {
  return (
    !row.invoice_id &&
    row.total_amount > 0 &&
    !row.invoice_review_required &&
    row.invoice_eligible_at !== null &&
    Date.parse(row.invoice_eligible_at) <= Date.now()
  )
}
function stageVariant(stage: Earning['stage']) {
  if (stage === 'paid') return 'success'
  if (stage === 'invoiced') return 'info'
  if (stage === 'review') return 'warning'
  if (stage === 'completed') return 'default'
  return 'secondary'
}
function reviewVariant(status: Earning['invoice_review_status']) {
  if (status === 'resolved') return 'success'
  if (status === 'pending') return 'warning'
  return 'destructive'
}
</script>
<template>
  <Card accent="blue" class="space-y-3 rounded-2xl">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-semibold">{{ linked ? 'Auftragshonorar' : 'Honorare' }}</h2>
      <div class="flex flex-wrap items-center gap-2">
        <label v-if="currencies.length > 1" class="flex items-center gap-2 text-xs font-medium">
          <span>Diagrammwährung</span>
          <Select
            class="min-h-9 w-24 text-xs"
            :model-value="trendCurrency"
            @update:model-value="chosenCurrency = $event ?? ''"
          >
            <option v-for="code in currencies" :key="code" :value="code">{{ code }}</option>
          </Select>
        </label>
        <Button v-if="linked" variant="link" size="sm" @click="$emit('clear')">Alle Honorare</Button>
      </div>
    </div>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('retry')" />
    <AsyncState v-else-if="!rows.length" state="empty" message="Keine Honorare für diese Auswahl." />
    <template v-else>
      <FinanceLineChart
        v-if="trend.months.length > 1"
        :label="'Honorarverlauf in ' + trendCurrency"
        :labels="trend.months.map(monthLabel)"
        :series="trendSeries"
        :format="(value: number) => money(value, trendCurrency)"
      />
      <ul class="divide-y">
        <li
          v-for="row in rows.slice(0, limit)"
          :key="row.claim_id"
          class="list-row-virtual space-y-2 py-3 text-sm wrap-anywhere"
        >
          <div class="flex flex-wrap items-baseline justify-between gap-2">
            <strong v-if="staff">{{ row.title }} · {{ row.lecturer_name }}</strong>
            <RouterLink
              v-else
              :to="{ path: '/orders', query: { job: row.job_id } }"
              class="font-medium text-primary underline"
              >{{ row.title }}</RouterLink
            >
            <span class="font-semibold tabular-nums">{{ money(row.total_amount, row.currency) }}</span>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <Button v-if="staff" variant="outline" size="sm" @click="$emit('reconcile', row)"
              >Auftragsabrechnung</Button
            >
            <ExportButton v-else format="pdf" size="sm" @click="$emit('reconcile', row)"
              >Auftragsbestätigung als PDF</ExportButton
            >
            <Button v-if="staff" variant="outline" size="sm" @click="$emit('series', row.claim_id)"
              >Teil- und Schlussrechnungen</Button
            >
            <Badge :variant="stageVariant(row.stage)">{{ earningStatus[row.stage] }}</Badge>
            <RouterLink
              v-if="row.invoice_id"
              class="text-primary underline"
              :to="{
                path: '/finance',
                query: staff
                  ? { mode: 'staff', reviewInvoice: row.invoice_id }
                  : { mode: 'personal', invoice: row.invoice_id },
              }"
              >Rechnung anzeigen</RouterLink
            >
            <Button v-else-if="!staff && canSubmitInvoice(row)" as-child size="sm">
              <RouterLink :to="{ path: '/finance', query: { invoice: 'new', claim: row.claim_id } }">
                <FilePlus2 aria-hidden="true" />Rechnung einreichen
              </RouterLink>
            </Button>
          </div>
          <div v-if="row.invoice_review_required" class="flex flex-wrap items-center gap-2">
            <span class="text-muted-foreground">Abrechnungsprüfung</span>
            <Badge :variant="reviewVariant(row.invoice_review_status)">
              {{
                row.invoice_review_status === 'resolved'
                  ? 'abgeschlossen'
                  : row.invoice_review_status === 'pending'
                    ? 'läuft'
                    : 'erforderlich'
              }}
            </Badge>
          </div>
          <p v-else-if="row.invoice_eligible_at && (row.stage === 'expected' || row.stage === 'completed')">
            Abrechenbar ab {{ financeTime(row.invoice_eligible_at) }}
          </p>
          <p v-if="row.invoice_review_note" class="text-muted-foreground">{{ row.invoice_review_note }}</p>
        </li>
      </ul>
      <InfiniteSentinel v-if="rows.length > limit" @visible="limit += 25" />
    </template>
  </Card>
</template>
