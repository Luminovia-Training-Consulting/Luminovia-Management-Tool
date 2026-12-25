<script setup lang="ts">
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import ActiveFilterChips from '~/components/molecules/ActiveFilterChips.vue'
import FinanceAnalyticsActivityGrid from '~/components/organisms/FinanceAnalyticsActivityGrid.vue'
import FinanceAnalyticsComparisonGrid from '~/components/organisms/FinanceAnalyticsComparisonGrid.vue'
import {
  ANALYTICS_ALL_METRICS,
  ANALYTICS_TABLE_UI,
  useFinanceAnalyticsCharts,
  type AnalyticsMonth,
} from '~/composables/finance/useFinanceAnalyticsCharts'
import { monthLabel } from '~/lib/finance-charts'
import type { AnalyticsCurrency } from '~/lib/finance-report-schema'
import type { FinanceScope } from '~/lib/finance-routes'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  months: AnalyticsMonth[]
  currency: AnalyticsCurrency
  scope: FinanceScope
}>()

const {
  amount,
  canSeeGrossAndMargin,
  metric,
  running,
  activityMode,
  phase,
  showActivityTable,
  showMoneyTable,
  showPaymentsTable,
  activityModeChoices,
  phaseChoices,
  onActivityModeChange,
  onPhaseChange,
  labels,
  fmt,
  fmtHours,
  fmtCount,
  toHours,
  activity,
  activityFormat,
  donutEntries,
  moneySeries,
  payments,
  hasPayments,
  hasMoney,
  comparisonSeries,
  hasComparison,
  statusPipelineDonut,
  pipelineEntries,
  selectedMonthIndex,
  selectedMonth,
  drilldownChips,
  onRemoveChip,
  onResetDrilldown,
  onSelectMonthIndex,
  onSelectPhaseSlice,
  kpiCards,
  metricItems,
  onMetricChange,
  activityColumns,
  activityRows,
  moneyColumns,
  moneyRows,
  paymentsColumns,
  paymentsRows,
} = useFinanceAnalyticsCharts(props)
</script>

<template>
  <div class="space-y-4" aria-label="Diagramme">
    <div :class="['grid gap-3', kpiCards.length >= 4 ? 'sm:grid-cols-2 xl:grid-cols-4' : 'sm:grid-cols-3']">
      <FinanceKpi
        v-for="card in kpiCards"
        :key="card.label"
        :label="card.label"
        :value="card.value"
        :tone="card.tone"
        :delta="card.delta"
        :delta-tone="card.deltaTone"
        :hint="card.hint"
      />
    </div>
    <ActiveFilterChips
      :chips="drilldownChips"
      aria-label="Aktive Diagrammauswahl"
      @remove="onRemoveChip"
      @reset="onResetDrilldown"
    />
    <UCard
      v-if="selectedMonth"
      :class="portalCardClass({ accent: 'sky' })"
      :ui="{ body: 'space-y-2 p-4 text-sm' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <strong class="font-display font-semibold">
          Monatsdetails · {{ monthLabel(selectedMonth.month) }}
        </strong>
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          @click="selectedMonthIndex = null"
        >
          Schließen
        </UButton>
      </div>
      <div class="flex flex-wrap gap-x-5 gap-y-1 tabular-nums text-muted">
        <span>Aufträge: {{ selectedMonth.past_assignments + selectedMonth.future_assignments }}</span>
        <span>
          Stunden: {{ fmtHours(toHours(selectedMonth.past_minutes + selectedMonth.future_minutes)) }}
        </span>
        <span v-if="amount(selectedMonth, 'past_gross') !== null">
          Brutto bisher: {{ fmt(amount(selectedMonth, 'past_gross')!) }}
        </span>
        <span v-if="amount(selectedMonth, 'past_net') !== null">
          Honorar bisher: {{ fmt(amount(selectedMonth, 'past_net')!) }}
        </span>
        <span v-if="amount(selectedMonth, 'known_platform_margin') !== null">
          Marge: {{ fmt(amount(selectedMonth, 'known_platform_margin')!) }}
        </span>
      </div>
    </UCard>
    <FinanceAnalyticsActivityGrid
      v-model:show-activity-table="showActivityTable"
      :activity-mode="activityMode"
      :activity-mode-choices="activityModeChoices"
      :phase="phase"
      :phase-choices="phaseChoices"
      :labels="labels"
      :activity="activity"
      :activity-format="activityFormat"
      :activity-columns="activityColumns"
      :activity-rows="activityRows"
      :donut-entries="donutEntries"
      :fmt-hours="fmtHours"
      @activity-mode-change="onActivityModeChange"
      @phase-change="onPhaseChange"
      @select-index="onSelectMonthIndex"
      @select-slice="onSelectPhaseSlice"
    />
    <FinanceAnalyticsComparisonGrid
      :has-comparison="hasComparison"
      :can-see-gross-and-margin="canSeeGrossAndMargin"
      :scope="scope"
      :currency="currency"
      :labels="labels"
      :comparison-series="comparisonSeries"
      :status-pipeline-donut="statusPipelineDonut"
      :pipeline-entries="pipelineEntries"
      :fmt="fmt"
      :fmt-count="fmtCount"
      @select-index="onSelectMonthIndex"
      @select-slice="onSelectPhaseSlice"
    />
    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'space-y-3' }">
      <div class="flex flex-wrap items-end justify-between gap-3">
        <h3 class="font-display text-base font-semibold tracking-tight">Geldverlauf · {{ currency }}</h3>
        <div class="flex flex-wrap items-end gap-3 text-sm">
          <label class="grid gap-1 font-medium">
            Kennzahl
            <USelect
              aria-label="Kennzahl"
              :items="metricItems"
              value-key="value"
              label-key="label"
              :model-value="metric"
              @update:model-value="onMetricChange"
            />
          </label>
          <UCheckbox v-model="running" label="Kumuliert" />
          <UButton
            v-if="hasMoney"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-table-2"
            class="rounded-full"
            :aria-pressed="showMoneyTable"
            @click="showMoneyTable = !showMoneyTable"
          >
            {{ showMoneyTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
          </UButton>
        </div>
      </div>
      <UTable
        v-if="hasMoney && showMoneyTable"
        :data="moneyRows"
        :columns="moneyColumns"
        :caption="ANALYTICS_ALL_METRICS[metric]"
        :get-row-id="(row) => row.id"
        :ui="ANALYTICS_TABLE_UI"
      >
        <template #empty>Keine Einträge</template>
      </UTable>
      <FinanceLineChart
        v-else-if="hasMoney"
        :label="ANALYTICS_ALL_METRICS[metric]"
        :labels="labels"
        :series="moneySeries"
        :format="fmt"
        @select-index="onSelectMonthIndex"
      />
      <p v-else class="text-sm text-muted">Keine Beträge in {{ currency }} für diese Kennzahl.</p>
    </UCard>
    <UCard v-if="hasPayments" :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'space-y-3' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-base font-semibold tracking-tight">Zahlungen · {{ currency }}</h3>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-table-2"
          class="rounded-full"
          :aria-pressed="showPaymentsTable"
          @click="showPaymentsTable = !showPaymentsTable"
        >
          {{ showPaymentsTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
        </UButton>
      </div>
      <UTable
        v-if="showPaymentsTable"
        :data="paymentsRows"
        :columns="paymentsColumns"
        caption="Zahlungen je Monat"
        :get-row-id="(row) => row.id"
        :ui="ANALYTICS_TABLE_UI"
      >
        <template #empty>Keine Einträge</template>
      </UTable>
      <FinanceBarChart
        v-else
        label="Zahlungen je Monat"
        :labels="labels"
        :series="payments"
        :format="fmt"
        @select-index="onSelectMonthIndex"
      />
    </UCard>
  </div>
</template>
