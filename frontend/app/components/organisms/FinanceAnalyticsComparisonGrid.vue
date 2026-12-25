<script setup lang="ts">
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import type { ChartSeries, DonutSlice } from '~/lib/finance-charts'
import type { AnalyticsCurrency } from '~/lib/finance-report-schema'
import type { FinanceScope } from '~/lib/finance-routes'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  hasComparison: boolean
  canSeeGrossAndMargin: boolean
  scope: FinanceScope
  currency: AnalyticsCurrency
  labels: string[]
  comparisonSeries: ChartSeries[]
  statusPipelineDonut: { isMoney: boolean; entries: { label: string; value: number }[] }
  pipelineEntries: { label: string; value: number }[]
  fmt: (value: number) => string
  fmtCount: (value: number) => string
}>()

const emit = defineEmits<{
  selectIndex: [index: number]
  selectSlice: [index: number, slice: DonutSlice]
}>()
</script>

<template>
  <div class="grid gap-4 lg:grid-cols-3">
    <UCard
      v-if="hasComparison"
      :class="['lg:col-span-2', portalCardClass({ accent: 'yellow' })]"
      :ui="{ body: 'space-y-3' }"
    >
      <h3 class="font-display text-base font-semibold tracking-tight">
        {{
          canSeeGrossAndMargin
            ? `Brutto / Netto / Plattformmarge im Vergleich · ${currency}`
            : scope === 'company'
              ? `Auftragswert & Zahlungen · ${currency}`
              : `Honorar & Auszahlungen · ${currency}`
        }}
      </h3>
      <FinanceBarChart
        :label="
          canSeeGrossAndMargin
            ? 'Brutto / Netto / Plattformmarge im Vergleich'
            : 'Vergleich im Berichtszeitraum'
        "
        :labels="labels"
        :series="comparisonSeries"
        :format="fmt"
        @select-index="emit('selectIndex', $event)"
      />
    </UCard>
    <UCard
      :class="[!hasComparison ? 'lg:col-span-3' : '', portalCardClass({ accent: 'peach' })]"
      :ui="{ body: 'space-y-3' }"
    >
      <h3 class="font-display text-base font-semibold tracking-tight">
        Zahlungsstatus &amp; Pipeline-Verteilung
      </h3>
      <FinanceDonut
        v-if="statusPipelineDonut.entries.length"
        label="Zahlungsstatus und Pipeline-Verteilung"
        :entries="statusPipelineDonut.entries"
        :format="statusPipelineDonut.isMoney ? fmt : fmtCount"
        @select-slice="(index, slice) => emit('selectSlice', index, slice)"
      />
      <FinanceDonut
        v-else-if="pipelineEntries.length"
        label="Pipeline-Verteilung"
        :entries="pipelineEntries"
        :format="fmtCount"
        @select-slice="(index, slice) => emit('selectSlice', index, slice)"
      />
      <p v-else class="text-sm text-muted">Keine Zahlungs- oder Pipeline-Werte im Zeitraum.</p>
      <div
        v-if="pipelineEntries.length && statusPipelineDonut.entries.length"
        class="border-t border-hairline/70 pt-2"
      >
        <p class="mb-1 text-xs font-medium text-muted">Auftrags-Pipeline</p>
        <ul class="flex flex-wrap gap-x-3 gap-y-1 text-xs tabular-nums">
          <li v-for="entry in pipelineEntries" :key="entry.label">
            <span class="text-muted">{{ entry.label }}:</span>
            <strong class="ms-1 font-semibold">{{ fmtCount(entry.value) }}</strong>
          </li>
        </ul>
      </div>
    </UCard>
  </div>
</template>
