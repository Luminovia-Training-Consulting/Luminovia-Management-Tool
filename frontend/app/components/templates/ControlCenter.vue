<script setup lang="ts">
import { computed, ref, shallowRef, onScopeDispose } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import { adminFailure, type AdminContext } from '~/lib/admin'
import {
  defaultPeriod,
  validPeriod,
  controlReport,
  confirmedFinance,
  queueGroups,
  type ControlCenter,
} from '~/lib/control'
import { toneAt } from '~/lib/tones'
import { exportForecast } from '~/lib/finance-forecast'
import { invoiceDate, money } from '~/lib/finance'
import ExportButton from '~/components/atoms/ExportButton.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import OperationsQueue from '~/components/molecules/OperationsQueue.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import StartPlanning from './StartPlanning.vue'
import TrainingIndicators from './TrainingIndicators.vue'
const props = defineProps<{ ctx: AdminContext }>()
const monthFormatter = new Intl.DateTimeFormat('de-DE', {
  month: 'long',
  year: 'numeric',
  timeZone: 'UTC',
})
function formatMonth(value: string) {
  const key = value.slice(0, 7)
  const parsed = new Date(key + '-01T00:00:00Z')
  return Number.isNaN(parsed.getTime()) ? key : monthFormatter.format(parsed)
}
const has = (permission: string) => props.ctx.permissions.includes(permission)
const draft = ref(defaultPeriod(props.ctx.zone)),
  period = shallowRef({ ...draft.value }),
  search = ref('')
const report = shallowRef<ControlCenter>(),
  finance = shallowRef<Awaited<ReturnType<typeof confirmedFinance>>>()
const error = ref<'unavailable' | 'denied'>(),
  financeError = ref(false),
  training = ref(false),
  exporting = ref(false)
const groups = computed(() => (report.value ? queueGroups(report.value, props.ctx.permissions) : []))
const openQueueCount = computed(() => groups.value.reduce((sum, group) => sum + group.items.length, 0))
const activeSections = computed(
  () =>
    groups.value.filter((group) => group.items.length > 0).length +
    ((report.value?.requests.length ?? 0) > 0 ? 1 : 0),
)
const requests = computed(() => {
  const query = search.value.trim().toLocaleLowerCase('de')
  const data = report.value
  if (!data) return []
  return data.requests
    .filter(
      (r) => !query || [r.title, r.organisation_name].some((v) => v.toLocaleLowerCase('de').includes(query)),
    )
    .map((item) => ({
      title: item.title,
      detail: item.organisation_name + ' · ' + dateTime(item.created_at, 'de', data.time_zone),
      to: item.job_id ? '/jobs/' + item.job_id : has('finance.gross.read') ? '/courses' : '',
    }))
})
let controller: AbortController | undefined
onScopeDispose(() => controller?.abort())
async function refresh() {
  if (!validPeriod(draft.value) || exporting.value) return
  controller?.abort()
  controller = new AbortController()
  const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
  period.value = { ...draft.value }
  search.value = ''
  error.value = undefined
  financeError.value = false
  report.value = undefined
  finance.value = undefined
  try {
    report.value = await controlReport(ctx, period.value)
    if (has('finance.manage')) {
      try {
        finance.value = await confirmedFinance(ctx, period.value)
      } catch {
        if (!ctx.signal.aborted) financeError.value = true
      }
    }
  } catch (e) {
    if (!ctx.signal.aborted) error.value = adminFailure(e)
  }
}
async function download() {
  if (exporting.value || !controller) return
  exporting.value = true
  const signal = AbortSignal.any([controller.signal, props.ctx.signal])
  try {
    const latest = await confirmedFinance({ ...props.ctx, signal }, period.value)
    signal.throwIfAborted()
    exportForecast(latest)
  } catch {
    financeError.value = true
  } finally {
    exporting.value = false
  }
}
void refresh()
</script>
<template>
  <div class="space-y-5">
    <PageHeader
      accent="lilac"
      title="Leitstand"
      description="Tagesbetrieb, offene Anfragen und bestätigte Finanzwerte."
    >
      <template #actions>
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink to="/changes">Änderungsanträge</NuxtLink>
        </Button>
        <Button v-if="has('audit.read') || has('audit.activity.read')" variant="tinted" shape="pill" as-child>
          <NuxtLink to="/admin/audit">Aktivitätsprotokoll</NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="refresh">
      <label class="grid gap-1 text-sm">Von<Input v-model="draft.from" type="date" required /></label
      ><label class="grid gap-1 text-sm"
        >Bis (exklusiv)<Input v-model="draft.until" type="date" required /></label
      ><Button type="submit" shape="pill" :disabled="!validPeriod(draft) || exporting">Aktualisieren</Button>
    </form>
    <Alert v-if="!validPeriod(draft)" tone="warning" role="alert">
      Bitte einen Zeitraum von 1 bis 93 Tagen wählen.
    </Alert>
    <AsyncState v-if="error" :state="error" @retry="refresh" />
    <AsyncState v-else-if="!report" state="loading" />
    <template v-else>
      <p class="text-sm text-muted-foreground">
        {{ invoiceDate(report.from) }} bis vor {{ invoiceDate(report.until) }} · {{ report.time_zone }}
      </p>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4" aria-label="Kennzahlenübersicht">
        <FinanceKpi tone="peach" label="Offene Anfragen" :value="String(report.requests.length)" />
        <FinanceKpi tone="mint" label="Offene Vorgänge" :value="String(openQueueCount)" />
        <FinanceKpi
          tone="blue"
          label="Gebuchte Finanzmonate"
          :value="
            has('finance.manage') ? (finance ? String(finance.months.length) : financeError ? '–' : '…') : '–'
          "
        />
        <FinanceKpi
          tone="lilac"
          label="Aktive Rubriken"
          :value="String(activeSections)"
          :hint="`von ${groups.length + 1} Bereichen`"
        />
      </div>
      <h2 class="font-display text-lg font-semibold tracking-tight">Tagesgeschäft</h2>
      <div class="grid gap-3 md:grid-cols-2 2xl:grid-cols-3">
        <OperationsQueue title="Unternehmensanfragen" accent="peach" :items="requests"
          ><SearchField
            v-if="report.requests.length > 8"
            v-model="search"
            label="Anfragen durchsuchen"
            placeholder="Unternehmen oder Titel"
        /></OperationsQueue>
        <OperationsQueue
          v-for="(group, index) in groups"
          :key="group.title"
          v-bind="group"
          :accent="toneAt(index + 1)"
        />
      </div>
      <template v-if="has('courses.manage') || has('finance.gross.read')">
        <Button variant="outline" shape="pill" :aria-expanded="training" @click="training = !training"
          >Trainingssteuerung {{ training ? 'ausblenden' : 'anzeigen' }}</Button
        >
        <TrainingIndicators v-if="training" :period="period" :ctx="ctx" />
      </template>
      <Card v-if="has('finance.manage')" accent="yellow" class="grid gap-3 rounded-2xl p-5 text-sm">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="font-display text-lg font-semibold tracking-tight">Bestätigte Aufträge und Zahlungen</h2>
          <ExportButton
            v-if="finance?.months.length"
            format="csv"
            :disabled="exporting"
            :loading="exporting"
            @click="download"
            >CSV exportieren</ExportButton
          >
        </div>
        <AsyncState v-if="financeError" state="unavailable" @retry="refresh" />
        <AsyncState v-else-if="!finance" state="loading" />
        <p v-else-if="!finance.months.length">Keine Buchungen.</p>
        <template v-else
          ><div
            v-for="month in finance.months"
            :key="month.month + month.currency"
            class="grid gap-2 border-t pt-2 tabular-nums md:grid-cols-2 xl:grid-cols-5"
          >
            <strong>{{ formatMonth(month.month) }} · {{ month.currency }}</strong>
            <span>Honorare {{ money(month.accepted_lecturer_cost, month.currency) }}</span
            ><span>Zahlungen {{ money(month.lecturer_invoice_payments, month.currency) }}</span>
            <template v-if="finance.gross_authorized"
              ><span
                >Umsatz
                {{
                  month.accepted_gross_known !== null
                    ? money(month.accepted_gross_known, month.currency)
                    : 'unbekannt'
                }}
                {{ month.unknown_gross_claims ? '(' + month.unknown_gross_claims + ' offen)' : '' }}</span
              ><span
                >Marge
                {{
                  month.accepted_margin_known !== null
                    ? money(month.accepted_margin_known, month.currency)
                    : 'unbekannt'
                }}</span
              ></template
            >
          </div></template
        >
      </Card>
      <StartPlanning v-if="has('courses.manage')" :ctx="ctx" />
    </template>
  </div>
</template>
