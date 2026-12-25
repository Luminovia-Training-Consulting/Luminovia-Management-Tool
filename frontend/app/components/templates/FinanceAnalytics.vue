<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onMounted,
  onScopeDispose,
  reactive,
  ref,
  shallowRef,
} from 'vue'
import { analyticsPreset, type AnalyticsPreset } from '../../../shared/finance/period'
import FinanceAnalyticsFilters from '~/components/organisms/FinanceAnalyticsFilters.vue'
import FinanceAnalyticsMonthGrid from '~/components/organisms/FinanceAnalyticsMonthGrid.vue'
const FinanceForecast = defineAsyncComponent(() => import('~/components/organisms/FinanceForecast.vue'))
const FinanceAnalyticsLearningResults = defineAsyncComponent(
  () => import('~/components/organisms/FinanceAnalyticsLearningResults.vue'),
)
const FinanceAnalyticsCharts = defineAsyncComponent(
  () => import('~/components/organisms/FinanceAnalyticsCharts.vue'),
)
const FinancePersonalScenario = defineAsyncComponent(
  () => import('~/components/organisms/FinancePersonalScenario.vue'),
)
const FinanceRevenueReport = defineAsyncComponent(
  () => import('~/components/organisms/FinanceRevenueReport.vue'),
)
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { assertCurrent } from '~/lib/portal-setup'
import { saveBlob } from '~/lib/document-download'
import { downloadReport, financeCsvRows, learningExportRows } from '~/lib/finance-report-export'
import { financeError, type FinanceError } from '~/lib/finance'
import { fetchReport, reportOrganisations, reportUntil } from '~/lib/finance-reports'
import type { FinanceRequest, FinanceScope } from '~/lib/finance-routes'
import type { AnalyticsCurrency } from '~/lib/finance-report-schema'
import { portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  request: FinanceRequest
  scope: FinanceScope
  learning: boolean
  allowExport: boolean
  permissions: readonly string[]
}>()

const { capabilities } = useInstallation()
const year = new Date().getFullYear()
const filter = reactive({
  from: year + '-01-01',
  through: year + '-12-31',
  organisation: '',
  status: 'all',
  search: '',
})
const currency = ref<AnalyticsCurrency>('EUR')
const orgs = shallowRef<{ id: string; name: string }[]>([])
const busy = ref(false)
const exporting = ref(false)
const failure = ref<FinanceError>()
const page = ref(1)
const active = ref('')
const report = shallowRef<Awaited<ReturnType<typeof fetchReport>>>()
const valid = computed(() => !!reportUntil(filter.from, filter.through))
function analyticsFilterKey(
  f: Pick<typeof filter, 'from' | 'through' | 'organisation' | 'status' | 'search'>,
): string {
  return JSON.stringify([f.from, f.through, f.organisation, f.status, f.search])
}
const modified = computed(() => active.value !== analyticsFilterKey(filter))
const months = computed(
  () =>
    report.value?.analytics?.months.map((month) => ({
      ...month,
      amounts: month.currencies[currency.value],
    })) ?? [],
)
const client = usePortal()
const { session } = usePortalAuth()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const downloadFailed = ref(false)
const ACCESS_TTL_MS = 60_000
const REPORT_TTL_MS = 60_000

function ensureCurrencyAvailable(nextReport: Awaited<ReturnType<typeof fetchReport>>) {
  const analyticsMonths = nextReport?.analytics?.months
  if (!analyticsMonths?.length) return
  if (!analyticsMonths.some((month) => month.currencies[currency.value] !== undefined)) {
    currency.value = 'EUR'
  }
}

async function waitForPrintPaint(): Promise<void> {
  await nextTick()
  if (typeof requestAnimationFrame !== 'function') return
  await new Promise<void>((resolve) => {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => resolve())
    })
  })
}

async function getCachedAccess(
  request: FinanceRequest,
  key: 'analytics_access' | 'learning_analytics_access',
) {
  const userId = session.value?.user.id
  if (!userId) return request(key)
  return swrPortalQuery(
    portalDomainKey(userId, `finance:${key}:${props.scope}`),
    ACCESS_TTL_MS,
    () => request(key),
    undefined,
    controller.signal,
  )
}

function applyPreset(preset: AnalyticsPreset) {
  const zone = report.value?.analytics?.time_zone ?? report.value?.learning?.time_zone ?? 'UTC'
  Object.assign(filter, analyticsPreset(preset, new Date(), zone))
  void load()
}

function updateFilter(patch: Partial<typeof filter>) {
  Object.assign(filter, patch)
}

async function load(next = 1, format?: 'csv' | 'json' | 'xlsx' | 'print') {
  if (format && (!props.allowExport || modified.value || !report.value || next !== page.value)) return
  downloadFailed.value = false
  if (busy.value || exporting.value || !valid.value || controller.signal.aborted) return
  if (format) exporting.value = true
  else {
    busy.value = true
    failure.value = undefined
    report.value = undefined
  }
  try {
    const access = await getCachedAccess(
      props.request,
      props.learning ? 'learning_analytics_access' : 'analytics_access',
    )
    if (controller.signal.aborted) return
    orgs.value = reportOrganisations(props.scope, props.learning, access)
    if (props.scope === 'company' && !filter.organisation) {
      const firstOrg = orgs.value[0]
      if (!firstOrg) {
        failure.value = 'denied'
        return
      }
      filter.organisation = firstOrg.id
    }
    if (filter.organisation && !orgs.value.some((o) => o.id === filter.organisation)) {
      filter.organisation = ''
      failure.value = 'denied'
      return
    }
    const filterSnapshot = { ...filter }
    const filterKey = analyticsFilterKey(filterSnapshot)
    const orgIds = orgs.value.map((o) => o.id)
    const userId = session.value?.user.id
    const reportLoader = () =>
      fetchReport(props.request, props.scope, props.learning, orgIds, filterSnapshot, next)
    const nextReport =
      !format && userId
        ? await swrPortalQuery(
            portalDomainKey(userId, `finance:report:${props.scope}:${props.learning}:${filterKey}:${next}`),
            REPORT_TTL_MS,
            reportLoader,
            (fresh) => {
              if (controller.signal.aborted) return
              if (active.value === filterKey && page.value === next) {
                report.value = fresh
                ensureCurrencyAvailable(fresh)
              }
            },
            controller.signal,
          )
        : await reportLoader()
    if (controller.signal.aborted) return
    report.value = nextReport
    ensureCurrencyAvailable(nextReport)
    active.value = filterKey
    page.value = next
    if (format) {
      try {
        if (format === 'xlsx' || format === 'print') {
          const owner = session.value
          if (!owner || !client) throw new Error('session_missing')
          let book: Blob | null = null
          let filename = ''
          if (props.learning) {
            const current = report.value.learning
            if (!current?.courses.length) throw new Error('report_empty')
            const table = learningExportRows(current, filter)
            book =
              format === 'xlsx'
                ? await (
                    await import('../../../shared/spreadsheet')
                  ).spreadsheetXlsxTemplate(table.headers, table.rows, 'LMS')
                : null
            filename = 'lms-' + filter.from + '-' + filter.through + '-' + page.value + '.xlsx'
          } else {
            const current = report.value.analytics
            if (!current) throw new Error('report_empty')
            if (format === 'xlsx') {
              const allRows = financeCsvRows(current, {
                scope: props.scope,
                organisation: filter.organisation || null,
                period: { from: filter.from, through: filter.through },
              })
              const headers = (allRows[0] ?? []).map((cell) => String(cell ?? ''))
              const rows = allRows
                .slice(1)
                .map((row) =>
                  row.map((cell) => (typeof cell === 'boolean' ? (cell ? 'Ja' : 'Nein') : (cell ?? null))),
                )
              book = await (
                await import('../../../shared/spreadsheet')
              ).spreadsheetXlsxTemplate(headers, rows, 'Finanzen')
              filename =
                'luminovia-finance-analytics-' +
                props.scope +
                '-' +
                filter.from +
                '-' +
                filter.through +
                '.xlsx'
            }
          }
          if (controller.signal.aborted) return
          await assertCurrent(client, owner)
          if (controller.signal.aborted) return
          if (!navigator.onLine || modified.value) throw new Error('report_changed')
          if (book) saveBlob(book, filename)
          else {
            exporting.value = false
            await waitForPrintPaint()
            if (controller.signal.aborted || !navigator.onLine || modified.value) return
            window.print()
          }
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
        if (!controller.signal.aborted) downloadFailed.value = true
      }
    }
  } catch (error) {
    if (!controller.signal.aborted) {
      if (format) downloadFailed.value = true
      else failure.value = financeError(error)
    }
  } finally {
    if (!controller.signal.aborted) {
      busy.value = false
      exporting.value = false
    }
  }
}

const canViewCommission = computed(
  () =>
    props.scope === 'staff' &&
    !props.learning &&
    (props.permissions.includes('finance.gross.read') || props.permissions.includes('finance.manage')),
)

onMounted(() => load())
</script>
<template>
  <section class="space-y-4" :aria-label="learning ? 'Lernbericht' : 'Aufträge und Zahlungen'">
    <h3 v-if="!learning" class="font-display text-lg font-semibold tracking-tight">Aufträge und Zahlungen</h3>
    <FinanceAnalyticsFilters
      v-model:currency="currency"
      :scope="scope"
      :learning="learning"
      :busy="busy || exporting"
      :valid="valid"
      :show-form="failure !== 'denied'"
      :show-export="allowExport"
      :modified="modified"
      :can-export="
        allowExport &&
        !modified &&
        !busy &&
        !exporting &&
        Boolean(report?.analytics || report?.learning?.courses.length)
      "
      :orgs="orgs"
      :filter="filter"
      @preset="applyPreset"
      @update-filter="updateFilter"
      @submit="load()"
      @export="load(page, $event)"
    />
    <UAlert
      v-if="downloadFailed"
      color="error"
      variant="soft"
      role="alert"
      title="Download fehlgeschlagen. Bitte die Verbindung prüfen."
    />
    <UAlert
      v-if="!valid"
      color="warning"
      variant="soft"
      role="alert"
      title="Bitte einen gültigen Zeitraum mit höchstens 731 Tagen auswählen."
    />
    <AsyncState v-else-if="busy || failure" :state="failure ?? 'loading'" @retry="load()" />
    <template v-else>
      <UAlert
        v-if="modified"
        color="info"
        variant="soft"
        role="status"
        title="Bitte den Bericht für die neuen Filter laden."
      />
      <FinanceAnalyticsLearningResults
        v-if="report?.learning"
        :report="report.learning"
        :page="page"
        :academy="Boolean(capabilities?.academy)"
        @page="load($event)"
      />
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
        <FinanceAnalyticsCharts :months="report.analytics.months" :currency="currency" :scope="scope" />
        <FinancePersonalScenario
          v-if="scope === 'personal'"
          :report="report.analytics"
          :period="{ from: filter.from, through: filter.through }"
          :currency="currency"
        />
        <FinanceAnalyticsMonthGrid
          :months="months"
          :time-zone="report.analytics.time_zone"
          :currency="currency"
        />
      </template>
    </template>
    <UCard
      v-if="canViewCommission"
      :class="[portalCardClass({ accent: 'mint' }), 'rounded-2xl']"
      :ui="{ body: 'space-y-4 p-5' }"
    >
      <h3 class="font-display text-base font-semibold tracking-tight">Provisionen &amp; Umsatzübersicht</h3>
      <FinanceRevenueReport
        :request="request"
        :organisation-id="filter.organisation"
        :user-id="session?.user.id"
      />
    </UCard>
  </section>
</template>
