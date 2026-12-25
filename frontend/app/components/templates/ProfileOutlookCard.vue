<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useLocale } from '~/composables/useLocale'
import { abortSignalAny } from '~/lib/abort-signal'
import {
  analyticsReportSchema,
  assertPersonalAnalyticsReport,
  formatLearningNumber,
  learningAnalyticsPreset,
  learningIntlLocale,
  learningPeriodUntil,
  summarizeProfileOutlook,
  type AnalyticsReport,
} from '~/lib/learning-analytics'
import { scopedRpc, type RequestContext } from '~/lib/scoped-rpc'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  ctx: RequestContext
  zone: string
}>()

const { locale, word } = useLocale()
const intlLocale = computed(() => learningIntlLocale(locale.value))
const report = shallowRef<AnalyticsReport>()
const state = ref<'loading' | 'ready' | 'error'>('loading')
const showTable = ref(false)
let controller: AbortController | undefined

const activeZone = computed(() => props.zone.trim() || 'UTC')
const period = computed(() => learningAnalyticsPreset('nextQuarter', new Date(), activeZone.value))

async function load() {
  controller?.abort()
  const nextController = new AbortController()
  controller = nextController
  state.value = 'loading'
  const currentPeriod = period.value
  const until = learningPeriodUntil(currentPeriod)
  if (!until) {
    state.value = 'error'
    return
  }
  try {
    const raw = await scopedRpc(
      { ...props.ctx, signal: abortSignalAny([props.ctx.signal, nextController.signal]), retry: 'read' },
      'analytics_report',
      {
        p_scope: 'personal',
        p_from: currentPeriod.from,
        p_until: until,
        p_organisation_id: null,
      },
    )
    if (nextController.signal.aborted) return
    report.value = assertPersonalAnalyticsReport(analyticsReportSchema.parse(raw))
    state.value = 'ready'
  } catch {
    if (!nextController.signal.aborted) {
      report.value = undefined
      state.value = 'error'
    }
  }
}

watch(
  () => [props.ctx.session.user.id, activeZone.value],
  () => void load(),
  { immediate: true },
)
onScopeDispose(() => controller?.abort())

const summary = computed(() =>
  report.value
    ? summarizeProfileOutlook(report.value, intlLocale.value, word('Geplante Stunden', 'Scheduled hours'))
    : undefined,
)

const fmtHours = (value: number) =>
  word(
    `${formatLearningNumber(value, intlLocale.value, 2)} Std.`,
    `${formatLearningNumber(value, intlLocale.value, 2)} h`,
  )

type MonthRow = { id: string; label: string; hours: string; assignments: string }

const tableRows = computed<MonthRow[]>(() =>
  (summary.value?.months ?? []).map((entry) => ({
    id: entry.month,
    label: entry.label,
    hours: fmtHours(entry.hours),
    assignments: formatLearningNumber(entry.assignments, intlLocale.value, 0),
  })),
)

const tableColumns = computed<TableColumn<MonthRow>[]>(() => [
  { accessorKey: 'label', header: word('Monat', 'Month') },
  { accessorKey: 'hours', header: word('Geplante Stunden', 'Scheduled hours') },
  { accessorKey: 'assignments', header: word('Starttermine', 'Upcoming starts') },
])
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid gap-4 p-4 sm:p-5' }">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="space-y-1">
        <h2 class="font-display text-lg font-semibold tracking-tight">
          {{ word('Nächste 90 Tage · Mein Ausblick', 'Next 90 days · My outlook') }}
        </h2>
        <p class="text-xs text-muted">
          {{
            word(
              `Persönliche Auswertung (${period.from} – ${period.through}, ${activeZone}). Keine Unternehmens- oder Teamdaten.`,
              `Personal projection (${period.from} – ${period.through}, ${activeZone}). No company or team data.`,
            )
          }}
        </p>
      </div>
      <UButton
        to="/finance/analytics"
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-chart-column"
        class="rounded-full"
      >
        {{ word('Persönliche Auswertung', 'Personal analytics') }}
      </UButton>
    </div>

    <AsyncState v-if="state === 'loading'" state="loading" />
    <AsyncState v-else-if="state === 'error'" state="unavailable" @retry="load()" />
    <template v-else-if="summary">
      <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <FinanceKpi
          :label="word('Bevorstehende Einsätze', 'Upcoming starts')"
          :value="formatLearningNumber(summary.starts, intlLocale, 0)"
          tone="blue"
        />
        <FinanceKpi
          :label="word('Geplante Stunden', 'Scheduled hours')"
          :value="fmtHours(summary.hours)"
          tone="mint"
        />
        <FinanceKpi
          v-for="fee in summary.fees"
          :key="fee.currency"
          :label="word(`Bestätigtes Honorar (${fee.currency})`, `Confirmed fees (${fee.currency})`)"
          :value="fee.formatted"
          tone="lilac"
        />
      </div>

      <template v-if="summary.hasDuration">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="text-sm font-medium text-default">
            {{ word('Geplante Stunden je Monat', 'Scheduled hours by month') }}
          </h3>
          <UButton
            color="neutral"
            variant="outline"
            size="xs"
            icon="i-lucide-table-2"
            class="rounded-full"
            :aria-pressed="showTable"
            @click="showTable = !showTable"
          >
            {{ showTable ? word('Diagramm', 'Chart') : word('Tabelle', 'Table') }}
          </UButton>
        </div>
        <UTable
          v-if="showTable"
          :data="tableRows"
          :columns="tableColumns"
          :get-row-id="(r) => r.id"
          :caption="word('Geplante Stunden je Monat', 'Scheduled hours by month')"
          :ui="{ root: 'overflow-x-auto', th: 'px-3 py-2 text-xs', td: 'px-3 py-2 text-sm tabular-nums' }"
        />
        <FinanceBarChart
          v-else
          :label="word('Geplante Stunden je Monat', 'Scheduled hours by month')"
          :labels="summary.months.map((entry) => entry.label)"
          :series="summary.series"
          :format="fmtHours"
        />
      </template>
      <p v-else class="text-sm text-muted">
        {{
          word(
            'Für die nächsten 90 Tage sind noch keine geplanten Unterrichtsstunden hinterlegt.',
            'No scheduled teaching hours are recorded for the next 90 days yet.',
          )
        }}
      </p>
    </template>
  </UCard>
</template>
