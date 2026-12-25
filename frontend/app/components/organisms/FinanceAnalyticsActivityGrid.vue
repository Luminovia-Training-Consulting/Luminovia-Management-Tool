<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import PortalToggleGroup from '~/components/atoms/PortalToggleGroup.vue'
import {
  ANALYTICS_TABLE_UI,
  type AnalyticsActivityMode,
  type AnalyticsPhaseFilter,
  type AnalyticsTableRow,
} from '~/composables/finance/useFinanceAnalyticsCharts'
import type { ChartSeries, DonutSlice } from '~/lib/finance-charts'
import { portalCardClass } from '~/lib/tones'

const showActivityTable = defineModel<boolean>('showActivityTable', { required: true })

defineProps<{
  activityMode: AnalyticsActivityMode
  activityModeChoices: readonly { value: string; label: string }[]
  phase: AnalyticsPhaseFilter
  phaseChoices: { value: string; label: string }[]
  labels: string[]
  activity: ChartSeries[]
  activityFormat: (value: number) => string
  activityColumns: TableColumn<AnalyticsTableRow>[]
  activityRows: AnalyticsTableRow[]
  donutEntries: { label: string; value: number }[]
  fmtHours: (value: number) => string
}>()

const emit = defineEmits<{
  activityModeChange: [value: unknown]
  phaseChange: [value: unknown]
  selectIndex: [index: number]
  selectSlice: [index: number, slice: DonutSlice]
}>()
</script>

<template>
  <div class="grid gap-4 lg:grid-cols-3">
    <UCard :class="['lg:col-span-2', portalCardClass({ accent: 'blue' })]" :ui="{ body: 'space-y-3' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-base font-semibold tracking-tight">Aktivität je Monat</h3>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-table-2"
          class="rounded-full"
          :aria-pressed="showActivityTable"
          @click="showActivityTable = !showActivityTable"
        >
          {{ showActivityTable ? 'Als Diagramm anzeigen' : 'Als Tabelle anzeigen' }}
        </UButton>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <PortalToggleGroup
          :model-value="activityMode"
          :items="activityModeChoices"
          label="Aktivitätseinheit"
          @update:model-value="emit('activityModeChange', $event)"
        />
        <PortalToggleGroup
          :model-value="phase"
          :items="phaseChoices"
          label="Phase filtern"
          @update:model-value="emit('phaseChange', $event)"
        />
      </div>
      <p v-if="activityMode === 'hours' && phase === 'open'" class="text-sm text-muted">
        Für offene Stellen sind keine Unterrichtsstunden hinterlegt.
      </p>
      <UTable
        v-else-if="showActivityTable"
        :data="activityRows"
        :columns="activityColumns"
        caption="Aktivität je Monat"
        :get-row-id="(row) => row.id"
        :ui="ANALYTICS_TABLE_UI"
      >
        <template #empty>Keine Einträge</template>
      </UTable>
      <FinanceBarChart
        v-else
        :label="activityMode === 'hours' ? 'Unterrichtsstunden je Monat' : 'Aufträge je Monat'"
        :labels="labels"
        :series="activity"
        :format="activityFormat"
        @select-index="emit('selectIndex', $event)"
      />
    </UCard>
    <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'space-y-3' }">
      <h3 class="font-display text-base font-semibold tracking-tight">Unterrichtszeit</h3>
      <FinanceDonut
        v-if="donutEntries.length"
        label="Unterrichtszeit bisher und geplant"
        :entries="donutEntries"
        :format="activityMode === 'hours' ? fmtHours : undefined"
        @select-slice="(index, slice) => emit('selectSlice', index, slice)"
      />
      <p v-else class="text-sm text-muted">Keine Unterrichtszeit für diese Phase.</p>
      <p class="text-xs text-muted">
        {{ activityMode === 'hours' ? 'Stunden im Berichtszeitraum' : 'Minuten im Berichtszeitraum' }}
      </p>
    </UCard>
  </div>
</template>
