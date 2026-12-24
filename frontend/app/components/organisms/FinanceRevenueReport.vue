<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { z } from 'zod'
import { readCommissionSnapshot, type CommissionRow } from '~/lib/commission-report'
import { saveBlob } from '~/lib/document-download'
import { financeError, money, type FinanceError } from '~/lib/finance'
import { computeTopBreakdowns } from '~/lib/finance-analytics-metrics'
import { getNumberFormatter } from '~/lib/format-cache'
import {
  commissionBreakdownSeries,
  commissionTotalsByCurrency,
  filterCommissionRows,
} from '~/lib/finance-charts'
import { csvText } from '~/lib/finance-csv'
import type { FinanceRequest } from '~/lib/finance-routes'
import { portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalToggleGroup from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'

type ScopeFilter = 'all' | 'confirmed' | 'open'

const props = defineProps<{
  request: FinanceRequest
  organisationId: string
  userId?: string
}>()

const loading = ref(false)
const loaded = ref(false)
const failure = ref<FinanceError>()
const rows = shallowRef<CommissionRow[]>([])

const search = ref('')
const statusFilter = ref<ScopeFilter>('all')
const currencyFilter = ref('')
const chartCurrency = ref('')
const limit = ref(25)

let requestToken = 0

async function fetchCommissionData(): Promise<{ denied: boolean; rows: CommissionRow[] }> {
  const access = z.object({ can_manage_gross: z.boolean() }).parse(await props.request('commission_access'))
  if (!access.can_manage_gross) return { denied: true, rows: [] }
  const data = await readCommissionSnapshot(props.request, props.organisationId || null)
  return { denied: false, rows: data }
}

async function load(force = false) {
  const token = ++requestToken
  loading.value = true
  failure.value = undefined
  try {
    const result =
      props.userId && !force
        ? await swrPortalQuery(
            portalDomainKey(props.userId, `finance:commission:${props.organisationId || 'all'}`),
            60_000,
            fetchCommissionData,
            (fresh) => {
              if (token !== requestToken) return
              if (fresh.denied) {
                rows.value = []
                failure.value = 'denied'
              } else {
                rows.value = fresh.rows
                loaded.value = true
              }
            },
          )
        : await fetchCommissionData()
    if (token !== requestToken) return
    if (result.denied) {
      rows.value = []
      failure.value = 'denied'
      return
    }
    rows.value = result.rows
    loaded.value = true
  } catch (error) {
    if (token === requestToken) failure.value = financeError(error)
  } finally {
    if (token === requestToken) loading.value = false
  }
}

onMounted(() => void load())
watch(
  () => props.organisationId,
  () => {
    loaded.value = false
    rows.value = []
    limit.value = 25
    void load()
  },
)
watch([search, statusFilter, currencyFilter], () => {
  limit.value = 25
})

const scopeChoices = [
  { value: 'all', label: 'Alle' },
  { value: 'confirmed', label: 'Bestätigt' },
  { value: 'open', label: 'Unbesetzt' },
] as const

function onScopeChange(value: unknown) {
  if (value === 'all' || value === 'confirmed' || value === 'open') statusFilter.value = value
}

const availableCurrencies = computed(() => [...new Set(rows.value.map((row) => row.currency))])
const currencyFilterItems = computed(() => [
  selectItem('Alle', ''),
  ...availableCurrencies.value.map((code) => selectItem(code, code)),
])

const filteredRows = computed(() =>
  filterCommissionRows(rows.value, {
    search: search.value,
    status: statusFilter.value,
    currency: currencyFilter.value,
  }),
)

const currencyTotals = computed(() => commissionTotalsByCurrency(filteredRows.value))
const chartCurrencyItems = computed(() =>
  currencyTotals.value.map((entry) => ({ label: entry.currency, value: entry.currency })),
)

const activeChartCurrency = computed<CommissionRow['currency'] | undefined>(() => {
  const codes = currencyTotals.value.map((entry) => entry.currency)
  if (currencyFilter.value && codes.includes(currencyFilter.value)) {
    return currencyFilter.value as CommissionRow['currency']
  }
  if (chartCurrency.value && codes.includes(chartCurrency.value)) {
    return chartCurrency.value as CommissionRow['currency']
  }
  return codes[0] as CommissionRow['currency'] | undefined
})

const breakdown = computed(() =>
  activeChartCurrency.value
    ? commissionBreakdownSeries(filteredRows.value, activeChartCurrency.value)
    : { labels: [], series: [] },
)

const topBreakdowns = computed(() =>
  activeChartCurrency.value
    ? computeTopBreakdowns(filteredRows.value, activeChartCurrency.value, 5)
    : { companies: [], lecturers: [] },
)

function onBreakdownSelect(index: number) {
  const label = breakdown.value.labels[index]
  if (!label) return
  if (label === 'Bestätigt') {
    statusFilter.value = statusFilter.value === 'confirmed' ? 'all' : 'confirmed'
  } else if (label === 'Unbesetzt') {
    statusFilter.value = statusFilter.value === 'open' ? 'all' : 'open'
  } else if (label !== 'Ohne Organisation' && label !== 'Weitere') {
    search.value = search.value === label ? '' : label
  }
}

const statusLabels: Record<string, string> = {
  accepted: 'Bestätigt',
  confirmed: 'Bestätigt',
  open: 'Offen',
  published: 'Veröffentlicht',
  unclaimed: 'Unbesetzt',
  completed: 'Abgeschlossen',
  finished: 'Abgeschlossen',
  cancelled: 'Storniert',
  canceled: 'Storniert',
  draft: 'Entwurf',
  in_progress: 'Laufend',
  running: 'Laufend',
  pending: 'Ausstehend',
  rejected: 'Abgelehnt',
}

function statusLabel(status: string): string {
  return statusLabels[status] ?? status
}

function statusColor(status: string): 'success' | 'info' | 'warning' | 'error' | 'neutral' {
  if (status === 'accepted' || status === 'confirmed' || status === 'completed' || status === 'finished') {
    return 'success'
  }
  if (status === 'in_progress' || status === 'running') return 'info'
  if (status === 'open' || status === 'published' || status === 'pending') return 'warning'
  if (status === 'cancelled' || status === 'canceled' || status === 'rejected') return 'error'
  return 'neutral'
}

function formatTotal(value: number | null, code: string): string {
  return value !== null ? money(value, code as CommissionRow['currency']) : '–'
}

const numberFormatter = getNumberFormatter('de-DE', {})
function formatChartMoney(value: number): string {
  return activeChartCurrency.value ? money(value, activeChartCurrency.value) : numberFormatter.format(value)
}

function missingHint(count: number): string | undefined {
  return count > 0 ? `${count} ohne Preisangabe` : undefined
}

function exportCsv() {
  if (!filteredRows.value.length) return
  const content = csvText([
    [
      'Auftrag',
      'Organisation',
      'Lehrkraft',
      'Status',
      'Zuordnung',
      'Preismodell',
      'Währung',
      'Umsatz brutto',
      'Plattformanteil %',
      'Plattformanteil',
      'Honorar netto',
      'Plätze',
    ],
    ...filteredRows.value.map((item) => [
      item.title,
      item.organisation_name ?? '',
      item.lecturer_name ?? '',
      statusLabel(item.status),
      item.claim_id ? 'Bestätigt' : 'Unbesetzt',
      item.pricing_model === 'legacy_net' ? 'Legacy netto' : 'Provision',
      item.currency,
      item.gross_total_amount ?? '',
      item.platform_percent ?? '',
      item.platform_total_amount ?? '',
      item.lecturer_net_total_amount ?? '',
      item.capacity ?? '',
    ]),
  ])
  saveBlob(new Blob([content], { type: 'text/csv;charset=utf-8' }), 'luminovia-platform-revenue.csv')
}

function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv') exportCsv()
}
</script>

<template>
  <div class="space-y-4">
    <AsyncState v-if="loading && !rows.length" state="loading" variant="cards" :count="3" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load(true)" />
    <AsyncState
      v-else-if="loaded && !rows.length"
      state="empty"
      message="Keine Provisionsdaten im gewählten Bereich."
    />
    <template v-else-if="rows.length">
      <div class="flex flex-wrap items-end gap-3 text-sm">
        <SearchField
          v-model="search"
          label="Umsätze suchen"
          placeholder="Auftrag, Organisation oder Lehrkraft"
          class="min-w-0 flex-1 basis-52"
        />
        <PortalToggleGroup
          :model-value="statusFilter"
          :items="scopeChoices"
          label="Zuordnung filtern"
          @update:model-value="onScopeChange"
        />
        <label v-if="availableCurrencies.length > 1" class="grid gap-1 font-medium">
          Währung
          <USelect
            :model-value="toSelectValue(currencyFilter)"
            :items="currencyFilterItems"
            value-key="value"
            label-key="label"
            @update:model-value="currencyFilter = fromSelectValue($event)"
          />
        </label>
        <FinanceExportMenu :options="['csv']" :disabled="!filteredRows.length" @select="onExportSelect" />
      </div>

      <AsyncState
        v-if="!filteredRows.length"
        state="empty"
        message="Keine Einträge entsprechen dem aktuellen Filter."
      />
      <template v-else>
        <section
          v-for="total in currencyTotals"
          :key="total.currency"
          class="space-y-2"
          :aria-label="'Summen ' + total.currency"
        >
          <p class="text-xs font-medium text-muted-foreground tabular-nums">
            {{ total.currency }} · {{ total.count }} Einträge ({{ total.confirmedCount }} bestätigt,
            {{ total.openCount }} unbesetzt)
          </p>
          <div class="grid gap-3 sm:grid-cols-3">
            <FinanceKpi
              label="Umsatz"
              :value="formatTotal(total.gross, total.currency)"
              :delta="
                total.gross && total.platform !== null
                  ? `Marge ${Math.round((total.platform / total.gross) * 100)} %`
                  : undefined
              "
              delta-tone="lilac"
              :hint="missingHint(total.missingGross)"
              tone="blue"
            />
            <FinanceKpi
              label="Honorare"
              :value="formatTotal(total.lecturerNet, total.currency)"
              :delta="
                total.gross && total.lecturerNet !== null
                  ? `Quote ${Math.round((total.lecturerNet / total.gross) * 100)} %`
                  : undefined
              "
              delta-tone="mint"
              :hint="missingHint(total.missingNet)"
              tone="mint"
            />
            <FinanceKpi
              label="Plattformanteil"
              :value="formatTotal(total.platform, total.currency)"
              :hint="missingHint(total.missingPlatform)"
              tone="lilac"
            />
          </div>
        </section>

        <UCard
          v-if="breakdown.labels.length && activeChartCurrency"
          :class="portalCardClass({ accent: 'blue' })"
          :ui="{ body: 'space-y-3' }"
        >
          <div class="flex flex-wrap items-end justify-between gap-2">
            <h3 class="font-display text-base font-semibold tracking-tight">
              Aufschlüsselung · {{ activeChartCurrency }}
            </h3>
            <label v-if="currencyTotals.length > 1 && !currencyFilter" class="grid gap-1 text-sm font-medium">
              Diagrammwährung
              <USelect
                :model-value="activeChartCurrency"
                :items="chartCurrencyItems"
                value-key="value"
                label-key="label"
                @update:model-value="chartCurrency = $event ?? ''"
              />
            </label>
          </div>
          <FinanceBarChart
            :label="'Umsatzaufschlüsselung in ' + activeChartCurrency"
            :labels="breakdown.labels"
            :series="breakdown.series"
            :format="formatChartMoney"
            @select-index="onBreakdownSelect"
          />
          <p class="text-xs text-muted-foreground">
            Klick auf einen Balken filtert die Liste nach Firma oder Zuordnung.
          </p>
        </UCard>

        <div
          v-if="activeChartCurrency && (topBreakdowns.companies.length || topBreakdowns.lecturers.length)"
          class="grid gap-4 lg:grid-cols-2"
        >
          <UCard
            v-if="topBreakdowns.companies.length"
            :class="portalCardClass({ accent: 'yellow' })"
            :ui="{ body: 'space-y-3 p-4' }"
          >
            <h3 class="font-display text-sm font-semibold tracking-tight">
              Top-Unternehmen · {{ activeChartCurrency }}
            </h3>
            <ul class="divide-y divide-hairline/70 text-sm">
              <li
                v-for="company in topBreakdowns.companies"
                :key="company.key"
                class="flex flex-wrap items-center justify-between gap-2 py-2"
              >
                <div class="min-w-0">
                  <UButton
                    type="button"
                    color="primary"
                    variant="link"
                    size="sm"
                    class="h-auto min-h-0 p-0 text-left font-medium"
                    @click="search = search === company.name ? '' : company.name"
                  >
                    {{ company.name }}
                  </UButton>
                  <p class="text-xs text-muted-foreground tabular-nums">
                    {{ company.count }} Auftrag/Aufträge
                    <template v-if="company.sharePercent !== null"> · {{ company.sharePercent }} %</template>
                  </p>
                </div>
                <strong class="shrink-0 font-semibold tabular-nums">
                  {{ formatTotal(company.gross ?? company.net, activeChartCurrency) }}
                </strong>
              </li>
            </ul>
          </UCard>

          <UCard
            v-if="topBreakdowns.lecturers.length"
            :class="portalCardClass({ accent: 'mint' })"
            :ui="{ body: 'space-y-3 p-4' }"
          >
            <h3 class="font-display text-sm font-semibold tracking-tight">
              Top-Lehrkräfte · {{ activeChartCurrency }}
            </h3>
            <ul class="divide-y divide-hairline/70 text-sm">
              <li
                v-for="lecturer in topBreakdowns.lecturers"
                :key="lecturer.key"
                class="flex flex-wrap items-center justify-between gap-2 py-2"
              >
                <div class="min-w-0">
                  <RouterLink
                    v-if="lecturer.id"
                    :to="`/people/${lecturer.id}`"
                    class="font-medium text-primary hover:underline"
                  >
                    {{ lecturer.name }}
                  </RouterLink>
                  <span v-else class="font-medium">{{ lecturer.name }}</span>
                  <p class="text-xs text-muted-foreground tabular-nums">
                    {{ lecturer.count }} Einsatz/Einsätze
                    <template v-if="lecturer.sharePercent !== null">
                      · {{ lecturer.sharePercent }} %</template
                    >
                  </p>
                </div>
                <strong class="shrink-0 font-semibold tabular-nums">
                  {{ formatTotal(lecturer.net ?? lecturer.gross, activeChartCurrency) }}
                </strong>
              </li>
            </ul>
          </UCard>
        </div>

        <div class="grid gap-3">
          <UCard
            v-for="item in filteredRows.slice(0, limit)"
            :key="item.job_id + '/' + (item.claim_id ?? 'open')"
            :class="[portalCardClass({ accent: 'mint' }), 'list-row-virtual rounded-xl']"
            :ui="{ body: 'grid gap-2 p-4 text-sm' }"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <RouterLink
                :to="{ path: '/job-board', query: { job: item.job_id } }"
                class="font-semibold text-primary hover:underline wrap-anywhere"
              >
                {{ item.title }}
              </RouterLink>
              <div class="flex flex-wrap items-center gap-1.5">
                <UBadge :color="item.claim_id ? 'success' : 'warning'" variant="subtle">
                  {{ item.claim_id ? 'Bestätigt' : 'Unbesetzt' }}
                </UBadge>
                <UBadge :color="statusColor(item.status)" variant="subtle">{{
                  statusLabel(item.status)
                }}</UBadge>
                <UBadge v-if="item.pricing_model === 'legacy_net'" color="neutral" variant="outline">
                  Legacy netto
                </UBadge>
              </div>
            </div>
            <p
              v-if="item.organisation_name || item.lecturer_name || item.capacity"
              class="text-xs text-muted-foreground"
            >
              {{
                [item.organisation_name, item.lecturer_name, item.capacity ? `${item.capacity} Plätze` : null]
                  .filter(Boolean)
                  .join(' · ')
              }}
            </p>
            <dl class="grid gap-2 tabular-nums sm:grid-cols-3">
              <div>
                <dt class="text-xs text-muted-foreground">Umsatz brutto</dt>
                <dd class="font-medium">
                  {{ item.gross_total_amount !== null ? money(item.gross_total_amount, item.currency) : '–' }}
                </dd>
              </div>
              <div>
                <dt class="text-xs text-muted-foreground">
                  Plattformanteil{{ item.platform_percent != null ? ` (${item.platform_percent} %)` : '' }}
                </dt>
                <dd class="font-medium">
                  {{
                    item.platform_total_amount !== null
                      ? money(item.platform_total_amount, item.currency)
                      : '–'
                  }}
                </dd>
              </div>
              <div>
                <dt class="text-xs text-muted-foreground">Honorar netto</dt>
                <dd class="font-medium">
                  {{
                    item.lecturer_net_total_amount !== null
                      ? money(item.lecturer_net_total_amount, item.currency)
                      : '–'
                  }}
                </dd>
              </div>
            </dl>
            <div class="flex flex-wrap gap-2 pt-1">
              <UButton
                :to="{ path: '/job-board', query: { job: item.job_id } }"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
              >
                {{ item.claim_id ? 'Provision & Split bearbeiten' : 'Auftrag bearbeiten' }}
              </UButton>
            </div>
          </UCard>
        </div>
        <InfiniteSentinel v-if="limit < filteredRows.length" @visible="limit += 25" />
      </template>
    </template>
  </div>
</template>
