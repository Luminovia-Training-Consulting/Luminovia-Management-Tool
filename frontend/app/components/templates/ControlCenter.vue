<script setup lang="ts">
import { DateTime } from 'luxon'
import { Printer } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef } from 'vue'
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
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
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
const StartPlanning = defineAsyncComponent(() => import('./StartPlanning.vue'))
const TrainingIndicators = defineAsyncComponent(() => import('./TrainingIndicators.vue'))
const props = defineProps<{ ctx: AdminContext }>()
const monthFormatter = getDateTimeFormatter('de-DE', {
  month: 'long',
  year: 'numeric',
  timeZone: 'UTC',
})
function formatMonth(value: string) {
  const key = value.slice(0, 7)
  const parsed = new Date(key + '-01T00:00:00Z')
  return Number.isNaN(parsed.getTime()) ? key : monthFormatter.format(parsed)
}
type PeriodPresetId = 'this-month' | 'next-30-days' | 'this-quarter'
const periodPresets: readonly { id: PeriodPresetId; label: string }[] = [
  { id: 'this-month', label: 'Dieser Monat' },
  { id: 'next-30-days', label: 'Nächste 30 Tage' },
  { id: 'this-quarter', label: 'Dieses Quartal' },
]
function presetRange(id: PeriodPresetId) {
  const now = DateTime.now().setZone(props.ctx.zone)
  switch (id) {
    case 'this-month': {
      const start = now.startOf('month')
      return { from: start.toISODate()!, until: start.plus({ months: 1 }).toISODate()! }
    }
    case 'next-30-days':
      return { from: now.toISODate()!, until: now.plus({ days: 30 }).toISODate()! }
    case 'this-quarter': {
      const start = now.startOf('quarter')
      return { from: start.toISODate()!, until: start.plus({ quarters: 1 }).toISODate()! }
    }
  }
}
function isPresetActive(id: PeriodPresetId) {
  const range = presetRange(id)
  return draft.value.from === range.from && draft.value.until === range.until
}
function applyPreset(id: PeriodPresetId) {
  if (exporting.value) return
  draft.value = presetRange(id)
  void refresh()
}
const has = (permission: string) => props.ctx.permissions.includes(permission)
const draft = ref(defaultPeriod(props.ctx.zone)),
  period = shallowRef({ ...draft.value }),
  search = ref(''),
  onlyActiveSections = ref(false)
const report = shallowRef<ControlCenter>(),
  finance = shallowRef<Awaited<ReturnType<typeof confirmedFinance>>>()
const error = ref<'unavailable' | 'denied'>(),
  financeError = ref(false),
  refreshing = ref(false),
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
const filteredGroups = computed(() => {
  const query = search.value.trim().toLocaleLowerCase('de')
  return groups.value
    .map((group, index) => {
      const groupMatches = !query || group.title.toLocaleLowerCase('de').includes(query)
      const items = groupMatches
        ? group.items
        : group.items.filter((item) =>
            [item.title, item.detail].some((val) => val.toLocaleLowerCase('de').includes(query)),
          )
      return { group: { ...group, items }, accent: toneAt(index + 1) }
    })
    .filter(({ group }) => !onlyActiveSections.value || group.items.length > 0)
})
const showRequestsSection = computed(() => !onlyActiveSections.value || requests.value.length > 0)
function exportOverviewCsv() {
  if (!report.value) return
  const rows: string[][] = [
    ...(showRequestsSection.value
      ? requests.value.map((item) => ['Unternehmensanfragen', item.title, item.detail, item.to])
      : []),
    ...filteredGroups.value.flatMap(({ group }) =>
      group.items.map((item) => [group.title, item.title, item.detail, item.to]),
    ),
  ]
  downloadCsv('luminovia-leitstand.csv', ['Bereich', 'Eintrag', 'Detail', 'Link'], rows)
}
function exportOverviewJson() {
  if (!report.value) return
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          {
            exported_at: new Date().toISOString(),
            period: period.value,
            requests: showRequestsSection.value ? requests.value : [],
            groups: filteredGroups.value.map(({ group }) => ({
              title: group.title,
              items: group.items,
            })),
            finance: finance.value ?? null,
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    'luminovia-leitstand.json',
  )
}
function printOverview() {
  if (typeof window !== 'undefined') window.print()
}
let controller: AbortController | undefined
onScopeDispose(() => controller?.abort())
async function refresh() {
  if (!validPeriod(draft.value) || exporting.value) return
  controller?.abort()
  const current = new AbortController()
  controller = current
  const ctx = { ...props.ctx, signal: AbortSignal.any([current.signal, props.ctx.signal]) }
  period.value = { ...draft.value }
  refreshing.value = true
  error.value = undefined
  financeError.value = false
  try {
    const nextReport = await controlReport(ctx, period.value)
    if (ctx.signal.aborted) return
    report.value = nextReport
    if (has('finance.manage')) {
      try {
        const nextFinance = await confirmedFinance(ctx, period.value)
        if (!ctx.signal.aborted) finance.value = nextFinance
      } catch {
        if (!ctx.signal.aborted) financeError.value = true
      }
    }
  } catch (e) {
    if (!ctx.signal.aborted) error.value = adminFailure(e)
  } finally {
    if (controller === current && !ctx.signal.aborted) refreshing.value = false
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
    if (!signal.aborted) financeError.value = true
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
        <ExportButton format="csv" :disabled="!report" @click="exportOverviewCsv">CSV-Export</ExportButton>
        <ExportButton format="json" :disabled="!report" @click="exportOverviewJson">JSON-Export</ExportButton>
        <Button type="button" variant="outline" size="sm" shape="pill" @click="printOverview">
          <Printer class="size-4" aria-hidden="true" />
          Drucken
        </Button>
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink to="/changes">Änderungsanträge</NuxtLink>
        </Button>
        <Button v-if="has('audit.read') || has('audit.activity.read')" variant="tinted" shape="pill" as-child>
          <NuxtLink to="/admin/audit">Aktivitätsprotokoll</NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <div class="flex flex-wrap items-end justify-between gap-3">
      <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="refresh">
        <label class="grid gap-1 text-sm">Von<Input v-model="draft.from" type="date" required /></label
        ><label class="grid gap-1 text-sm"
          >Bis (exklusiv)<Input v-model="draft.until" type="date" required /></label
        ><Button type="submit" shape="pill" :disabled="!validPeriod(draft) || exporting"
          >Aktualisieren</Button
        >
      </form>
      <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Schnellauswahl Zeitraum">
        <Button
          v-for="preset in periodPresets"
          :key="preset.id"
          type="button"
          size="sm"
          shape="pill"
          :variant="isPresetActive(preset.id) ? 'tinted' : 'outline'"
          :disabled="exporting"
          @click="applyPreset(preset.id)"
        >
          {{ preset.label }}
        </Button>
      </div>
    </div>
    <Alert v-if="!validPeriod(draft)" tone="warning" role="alert">
      Bitte einen Zeitraum von 1 bis 93 Tagen wählen.
    </Alert>
    <AsyncState v-if="error && !report" :state="error" @retry="refresh" />
    <AsyncState v-else-if="!report" state="loading" />
    <template v-else>
      <Alert v-if="error" tone="destructive">
        Aktualisierung fehlgeschlagen. Der zuletzt geladene Stand bleibt sichtbar.
      </Alert>
      <p class="text-sm text-muted-foreground">
        {{ invoiceDate(report.from) }} bis vor {{ invoiceDate(report.until) }} · {{ report.time_zone
        }}<span v-if="refreshing"> · Aktualisiere …</span>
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
      <div class="flex flex-wrap items-center gap-3">
        <SearchField
          v-model="search"
          class="w-full sm:min-w-60 sm:flex-1"
          label="Tagesgeschäft durchsuchen"
          placeholder="Rubrik, Unternehmen, Titel oder Detail"
        />
        <Button
          type="button"
          size="sm"
          shape="pill"
          :variant="onlyActiveSections ? 'tinted' : 'outline'"
          :aria-pressed="onlyActiveSections"
          @click="onlyActiveSections = !onlyActiveSections"
        >
          Nur aktive Rubriken
        </Button>
      </div>
      <h2 class="font-display text-lg font-semibold tracking-tight">Tagesgeschäft</h2>
      <p v-if="!showRequestsSection && !filteredGroups.length" class="text-sm text-muted-foreground">
        Keine aktiven Rubriken für diesen Filter gefunden.
      </p>
      <div v-else class="grid gap-3 md:grid-cols-2 2xl:grid-cols-3">
        <OperationsQueue
          v-if="showRequestsSection"
          title="Unternehmensanfragen"
          accent="peach"
          :items="requests"
        />
        <OperationsQueue
          v-for="{ group, accent } in filteredGroups"
          :key="group.title"
          v-bind="group"
          :accent="accent"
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
