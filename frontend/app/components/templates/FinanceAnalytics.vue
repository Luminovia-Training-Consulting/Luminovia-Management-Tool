<script setup lang="ts">
import { DateTime } from 'luxon'
import {
  analyticsPreset,
  analyticsPresets,
  staffAnalyticsPresets,
  type AnalyticsPreset,
} from '../../../shared/finance/period'
import FinanceForecast from '~/components/organisms/FinanceForecast.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { assertCurrent } from '~/lib/portal-setup'
import { saveBlob } from '~/lib/document-download'
import { nextTick, onScopeDispose } from 'vue'
import { downloadReport, learningExportRows } from '~/lib/finance-report-export'
import { computed, ref, reactive, onMounted, shallowRef } from 'vue'
import { financeError, financeCurrencies, type FinanceError, money } from '~/lib/finance'
import { fetchReport, reportOrganisations, reportUntil } from '~/lib/finance-reports'
import type { FinanceRequest, FinanceScope } from '~/lib/finance-routes'
import { learningReportStatus, type AnalyticsCurrency } from '~/lib/finance-report-schema'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{
  request: FinanceRequest
  scope: FinanceScope
  learning: boolean
  allowExport: boolean
  permissions: readonly string[]
}>()
const year = new Date().getFullYear()
const filter = reactive({
  from: year + '-01-01',
  through: year + '-12-31',
  organisation: '',
  status: 'all',
  search: '',
})
const presets = {
  around: 'Rund um heute',
  historyYear: 'Letzte 12 Monate',
  nextQuarter: 'Nächste 90 Tage',
  nextCalendarYear: 'Nächstes Jahr',
  yearToDate: 'Seit Jahresbeginn',
  previousQuarter: 'Vorheriges Quartal',
}
function applyPreset(preset: AnalyticsPreset) {
  const zone = report.value?.analytics?.time_zone ?? report.value?.learning?.time_zone ?? 'UTC'
  Object.assign(filter, analyticsPreset(preset, DateTime.now().setZone(zone)))
}
const currency = ref<AnalyticsCurrency>('EUR')
const orgs = ref<{ id: string; name: string }[]>([])
const statusLabels = {
  all: 'Alle Kurse',
  draft: 'Entwurf',
  running: 'Laufend',
  upcoming: 'Anstehend',
  finished: 'Abgeschlossen',
  archived: 'Archiviert',
}
const busy = ref(false),
  failure = ref<FinanceError>(),
  page = ref(1),
  active = ref('')
const report = shallowRef<Awaited<ReturnType<typeof fetchReport>>>()
const valid = computed(() => !!reportUntil(filter.from, filter.through))
const modified = computed(() => active.value !== JSON.stringify(filter))
const months = computed(
  () =>
    report.value?.analytics?.months.map((month) => ({
      ...month,
      amounts: month.currencies[currency.value],
    })) ?? [],
)
const measures = {
  past_net: 'Honorar bisher',
  future_net: 'Honorar geplant',
  past_gross: 'Auftragswert bisher',
  future_gross: 'Auftragswert geplant',
  known_platform_margin: 'Bekannte Marge',
  lecturer_cash: 'Honorarzahlungen',
  customer_cash: 'Kundenzahlungen',
}
const client = usePortal(),
  { session } = usePortalAuth()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const downloadFailed = ref(false)
async function load(next = 1, format?: 'csv' | 'json' | 'xlsx' | 'print') {
  if (format && (!props.allowExport || modified.value || !report.value || next !== page.value)) return
  downloadFailed.value = false
  if (busy.value || !valid.value) return
  busy.value = true
  failure.value = undefined
  report.value = undefined
  try {
    const access = await props.request(props.learning ? 'learning_analytics_access' : 'analytics_access')
    orgs.value = reportOrganisations(props.scope, props.learning, access)
    if (props.scope === 'company' && !filter.organisation) filter.organisation = orgs.value[0]!.id
    if (filter.organisation && !orgs.value.some((o) => o.id === filter.organisation)) {
      filter.organisation = ''
      failure.value = 'denied'
      return
    }
    report.value = await fetchReport(
      props.request,
      props.scope,
      props.learning,
      orgs.value.map((o) => o.id),
      filter,
      next,
    )
    active.value = JSON.stringify(filter)
    page.value = next
    if (format) {
      try {
        if (format === 'xlsx' || format === 'print') {
          const owner = session.value,
            current = report.value.learning
          if (!owner || !client || !current?.courses.length) throw new Error('report_empty')
          const table = learningExportRows(current, filter)
          const book =
            format === 'xlsx'
              ? await (
                  await import('../../../shared/spreadsheet')
                ).spreadsheetXlsxTemplate(table.headers, table.rows, 'LMS')
              : null
          if (!book) {
            busy.value = false
            await nextTick()
          }
          await assertCurrent(client, owner)
          controller.signal.throwIfAborted()
          if (!navigator.onLine || modified.value || report.value?.learning !== current)
            throw new Error('report_changed')
          if (book) saveBlob(book, 'lms-' + filter.from + '-' + filter.through + '-' + page.value + '.xlsx')
          else window.print()
        } else
          downloadReport(
            report.value,
            {
              scope: props.scope,
              organisation: filter.organisation || null,
              period: { from: filter.from, through: filter.through },
            },
            next,
            format,
          )
      } catch {
        downloadFailed.value = true
      }
    }
  } catch (error) {
    failure.value = financeError(error)
  } finally {
    busy.value = false
  }
}
onMounted(() => load())
</script>
<template>
  <section class="space-y-4">
    <h2 class="text-xl font-semibold">{{ learning ? 'Lernbericht' : 'Aufträge und Zahlungen' }}</h2>
    <div v-if="failure !== 'denied'" class="flex flex-wrap gap-1">
      <Button
        v-for="preset in scope === 'staff'
          ? [...analyticsPresets, ...staffAnalyticsPresets]
          : analyticsPresets"
        :key="preset"
        size="sm"
        variant="ghost"
        :disabled="busy"
        @click="applyPreset(preset)"
        >{{ presets[preset] }}</Button
      >
    </div>
    <form v-if="failure !== 'denied'" @submit.prevent="load()" class="flex flex-wrap items-end gap-3 text-sm">
      <label class="grid min-w-0 flex-1 basis-36 gap-1"
        >Von<Input type="date" v-model="filter.from" :disabled="busy" required
      /></label>
      <label class="grid min-w-0 flex-1 basis-36 gap-1"
        >Bis einschließlich<Input type="date" v-model="filter.through" :disabled="busy" required
      /></label>
      <label v-if="orgs.length" class="grid min-w-0 flex-1 basis-52 gap-1"
        >Firma<Select v-model="filter.organisation" :disabled="busy"
          ><option v-if="scope === 'staff'" value="">Alle Firmen</option>
          <option v-for="org in orgs" :value="org.id" :key="org.id">{{ org.name }}</option></Select
        ></label
      >
      <template v-if="learning">
        <Select class="max-w-52" v-model="filter.status" aria-label="Kursstatus" :disabled="busy"
          ><option v-for="item in learningReportStatus.options" :key="item" :value="item">
            {{ statusLabels[item] }}
          </option></Select
        >
        <SearchField
          class="min-w-0 flex-1 basis-48"
          v-model="filter.search"
          label="Kurs suchen"
          placeholder="Kurs suchen"
          maxlength="100"
          :disabled="busy"
        />
      </template>
      <label v-else class="grid gap-1"
        >Währung<Select v-model="currency"
          ><option v-for="code in financeCurrencies" :key="code">{{ code }}</option></Select
        ></label
      >
      <Button type="submit" :disabled="busy || !valid">Bericht laden</Button>
    </form>
    <div
      v-if="allowExport && !modified && !busy && (report?.analytics || report?.learning?.courses.length)"
      class="flex flex-wrap gap-2"
    >
      <Button variant="outline" @click="load(page, 'csv')">{{
        learning ? 'Aktuelle Seite als CSV' : 'Bericht als CSV'
      }}</Button>
      <Button v-if="learning" variant="outline" @click="load(page, 'xlsx')">Aktuelle Seite als XLSX</Button>
      <Button v-if="learning" variant="outline" @click="load(page, 'print')">Aktuelle Seite drucken</Button>
      <Button v-if="!learning" variant="outline" @click="load(page, 'json')">Bericht als JSON</Button>
    </div>
    <p v-if="downloadFailed" role="alert" class="text-destructive">
      Download fehlgeschlagen. Bitte die Verbindung prüfen.
    </p>
    <p v-if="!valid" role="alert">Bitte einen gültigen Zeitraum mit höchstens 731 Tagen auswählen.</p>
    <AsyncState v-else-if="busy || failure" :state="failure ?? 'loading'" @retry="load()" />
    <p v-else-if="modified" role="status">Bitte den Bericht für die neuen Filter laden.</p>
    <template v-else-if="report?.learning">
      <p class="text-sm text-muted-foreground">
        {{ report.learning.time_zone }} · {{ report.learning.totals.courses }} Kurse ·
        {{ report.learning.totals.participants }} Personen ·
        {{ report.learning.totals.completions }} Abschlüsse ·
        {{ report.learning.totals.certificates }} Zertifikate
      </p>
      <AsyncState v-if="!report.learning.courses.length" state="empty" />
      <Card v-for="course in report.learning.courses" :key="course.id" class="space-y-1 break-words">
        <p class="text-sm text-muted-foreground">
          {{ course.organisation }} · {{ statusLabels[course.status] }}
        </p>
        <h3 class="font-medium">{{ course.title }}</h3>
        <p>
          {{ course.enrolments }} Anmeldungen · {{ course.completions }} Abschlüsse ·
          {{ course.certificates }} Zertifikate
        </p>
        <p class="text-sm text-muted-foreground">
          {{ course.sessions }} Termine · {{ course.minutes }} Minuten · {{ course.present }} anwesend ·
          {{ course.excused }} entschuldigt · {{ course.absent }} abwesend
        </p>
      </Card>
      <div
        v-if="page > 1 || page * 25 < report.learning.totals.courses"
        class="flex flex-wrap items-center gap-3"
      >
        <Button variant="outline" :disabled="page === 1" @click="load(page - 1)">Zurück</Button> Seite
        {{ page }}
        <Button
          variant="outline"
          :disabled="page * 25 >= report.learning.totals.courses"
          @click="load(page + 1)"
          >Weiter</Button
        >
      </div>
    </template>
    <template v-else-if="report?.analytics">
      <FinanceForecast
        v-if="
          scope === 'staff' &&
          !filter.organisation &&
          report.analytics.can_model_pipeline &&
          permissions.includes('finance.manage')
        "
        :request="request"
        :permissions="permissions"
        :from="filter.from"
        :until="reportUntil(filter.from, filter.through) ?? ''"
        :zone="report.analytics.time_zone"
      />
      <p class="text-sm text-muted-foreground">
        Zeitzone {{ report.analytics.time_zone }} · Beträge in {{ currency }} ohne Umrechnung
      </p>
      <div class="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
        <Card v-for="month in months" :key="month.month" class="space-y-2">
          <h3 class="font-semibold">{{ month.month.slice(5, 7) }} / {{ month.month.slice(0, 4) }}</h3>
          <p v-if="month.history">
            {{ month.past_assignments }} bisherige Aufträge · {{ month.past_minutes }} Min.
          </p>
          <p v-if="month.forecast">
            {{ month.future_assignments }} geplante Aufträge · {{ month.future_minutes }} Min.
          </p>
          <p v-if="month.open_positions !== null">{{ month.open_positions }} offene Stellen</p>
          <dl v-if="month.amounts" class="space-y-1 border-t pt-2 text-sm">
            <template v-for="(label, key) in measures" :key="key"
              ><div v-if="month.amounts[key] != null" class="flex flex-wrap justify-between gap-1">
                <dt class="text-muted-foreground">{{ label }}</dt>
                <dd class="tabular-nums">{{ money(month.amounts[key]!, currency) }}</dd>
              </div></template
            >
          </dl>
          <p v-if="month.amounts?.missing_gross" class="text-sm">
            Unvollständige Auftragswerte ({{ month.amounts.missing_gross }})
          </p>
        </Card>
      </div>
    </template>
  </section>
</template>
