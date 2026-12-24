<script setup lang="ts">
import { chartHeight, chartWidth, compactNumber, paletteAt, type ChartSeries } from '~/lib/finance-charts'
import {
  chartTickY,
  formatReadoutValue,
  type ChartAxis,
  type ChartTickSets,
} from '~/lib/finance-chart-layout'

withDefaults(
  defineProps<{
    label: string
    labels: readonly string[]
    series: readonly ChartSeries[]
    axis: ChartAxis
    activeIndex: number | null
    tickSets: ChartTickSets
    format: (value: number) => string
    edgeAligned?: boolean
  }>(),
  { edgeAligned: false },
)

const emit = defineEmits<{
  pointerLeave: []
  step: [delta: number]
  clear: []
}>()
</script>

<template>
  <figure class="space-y-2" role="group" :aria-label="label">
    <ul v-if="series.length > 1" class="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
      <li v-for="(entry, index) in series" :key="entry.key" class="flex items-center gap-1.5">
        <span :class="['size-2.5 rounded-sm', paletteAt(index).swatch]" aria-hidden="true" />{{ entry.label }}
      </li>
    </ul>
    <div
      class="flex min-h-7 flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border border-hairline bg-surface-muted/50 px-2.5 py-1 text-xs tabular-nums"
      aria-live="polite"
    >
      <template v-if="activeIndex !== null && labels[activeIndex] !== undefined">
        <strong class="font-semibold text-foreground">{{ labels[activeIndex] }}</strong>
        <span
          v-for="(entry, seriesIndex) in series"
          :key="entry.key"
          class="inline-flex items-center gap-1.5 text-muted-foreground"
        >
          <span :class="['size-2 shrink-0 rounded-xs', paletteAt(seriesIndex).swatch]" aria-hidden="true" />
          <span>{{ entry.label }}:</span>
          <strong class="font-medium text-foreground">{{
            formatReadoutValue(entry, activeIndex, format)
          }}</strong>
        </span>
      </template>
      <span v-else class="text-muted-foreground">Wert per Mauszeiger oder Fokus anzeigen</span>
    </div>
    <div class="flex gap-2">
      <div
        class="flex h-40 shrink-0 flex-col justify-between text-right text-[0.65rem] tabular-nums text-muted-foreground"
        aria-hidden="true"
      >
        <span v-for="tick in axis.ticks" :key="tick">{{ compactNumber(tick) }}</span>
      </div>
      <div class="min-w-0 flex-1 overflow-hidden">
        <svg
          :viewBox="`0 0 ${chartWidth} ${chartHeight}`"
          preserveAspectRatio="none"
          class="h-40 w-full overflow-visible"
          role="img"
          :aria-label="label"
          @pointerleave="emit('pointerLeave')"
          @keydown.left.prevent="emit('step', -1)"
          @keydown.right.prevent="emit('step', 1)"
          @keydown.escape="emit('clear')"
        >
          <line
            v-for="tick in axis.ticks"
            :key="tick"
            x1="0"
            :x2="chartWidth"
            :y1="chartTickY(axis, tick)"
            :y2="chartTickY(axis, tick)"
            class="stroke-muted-foreground/25"
            stroke-width="1"
            vector-effect="non-scaling-stroke"
          />
          <line
            v-if="axis.bounds.min < 0"
            x1="0"
            :x2="chartWidth"
            :y1="axis.zeroY"
            :y2="axis.zeroY"
            class="stroke-foreground/40"
            stroke-width="1.25"
            vector-effect="non-scaling-stroke"
          />
          <slot />
        </svg>
        <div class="mt-1 flex text-[0.65rem] text-muted-foreground" aria-hidden="true">
          <span
            v-for="(entry, index) in labels"
            :key="index + ':' + entry"
            :class="[
              'flex min-w-0 flex-1',
              edgeAligned
                ? labels.length === 1
                  ? 'justify-center'
                  : index === 0
                    ? 'justify-start'
                    : index === labels.length - 1
                      ? 'justify-end'
                      : 'justify-center'
                : 'justify-center px-0.5',
            ]"
          >
            <span
              v-if="tickSets.desktop.has(index)"
              :class="[
                tickSets.mobile.has(index) ? 'whitespace-nowrap' : 'hidden whitespace-nowrap sm:inline',
                activeIndex === index ? 'font-semibold text-foreground' : '',
              ]"
            >
              {{ entry }}
            </span>
          </span>
        </div>
      </div>
    </div>
  </figure>
</template>
