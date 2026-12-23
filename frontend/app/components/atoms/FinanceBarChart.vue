<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  axisTicks,
  barRects,
  barSlotBounds,
  chartHeight,
  chartWidth,
  compactNumber,
  niceMax,
  paletteAt,
  seriesMax,
  xAxisTickIndices,
  type ChartSeries,
} from '~/lib/finance-charts'

const props = defineProps<{
  label: string
  labels: readonly string[]
  series: readonly ChartSeries[]
  format?: (value: number) => string
}>()

const hoveredIndex = ref<number | null>(null)
const focusedIndex = ref<number | null>(null)
const activeIndex = computed(() => hoveredIndex.value ?? focusedIndex.value)

watch(
  () => props.labels.length,
  (length) => {
    if (hoveredIndex.value !== null && hoveredIndex.value >= length) hoveredIndex.value = null
    if (focusedIndex.value !== null && focusedIndex.value >= length) focusedIndex.value = null
  },
)

const max = computed(() => niceMax(seriesMax(props.series)))
const ticks = computed(() => axisTicks(max.value).reverse())
const rects = computed(() => barRects(props.series, props.labels.length, max.value))
const tickSet = computed(
  () => new Set(xAxisTickIndices(props.labels.length, props.labels.length <= 6 ? props.labels.length : 6)),
)
const activeSlot = computed(() =>
  activeIndex.value !== null ? barSlotBounds(props.labels.length, activeIndex.value) : null,
)
const show = (value: number) => (props.format ?? compactNumber)(value)
const tickLabel = (value: number) => compactNumber(value)

function readoutValue(entry: ChartSeries, index: number): string {
  const value = entry.values[index]
  return typeof value === 'number' && Number.isFinite(value) ? show(value) : '–'
}

function slotAriaLabel(index: number): string {
  const details = props.series.map((entry) => `${entry.label} ${readoutValue(entry, index)}`).join(', ')
  return `${props.labels[index] ?? ''}: ${details}`
}

function stepFocus(delta: number) {
  if (!props.labels.length) return
  const base = activeIndex.value ?? (delta > 0 ? -1 : props.labels.length)
  focusedIndex.value = Math.min(props.labels.length - 1, Math.max(0, base + delta))
}

function onSlotBlur(index: number) {
  if (focusedIndex.value === index) focusedIndex.value = null
}

function clearSelection() {
  hoveredIndex.value = null
  focusedIndex.value = null
}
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
          <strong class="font-medium text-foreground">{{ readoutValue(entry, activeIndex) }}</strong>
        </span>
      </template>
      <span v-else class="text-muted-foreground">Wert per Mauszeiger oder Fokus anzeigen</span>
    </div>
    <div class="flex gap-2">
      <div
        class="flex h-40 shrink-0 flex-col justify-between text-right text-[0.65rem] tabular-nums text-muted-foreground"
        aria-hidden="true"
      >
        <span v-for="tick in ticks" :key="tick">{{ tickLabel(tick) }}</span>
      </div>
      <div class="min-w-0 flex-1">
        <svg
          :viewBox="`0 0 ${chartWidth} ${chartHeight}`"
          preserveAspectRatio="none"
          class="h-40 w-full overflow-visible"
          role="img"
          :aria-label="label"
          @pointerleave="hoveredIndex = null"
          @keydown.left.prevent="stepFocus(-1)"
          @keydown.right.prevent="stepFocus(1)"
          @keydown.escape="clearSelection"
        >
          <line
            v-for="tick in ticks"
            :key="tick"
            x1="0"
            x2="100"
            :y1="chartHeight - (tick / max) * chartHeight"
            :y2="chartHeight - (tick / max) * chartHeight"
            class="stroke-hairline"
            stroke-width="1"
            vector-effect="non-scaling-stroke"
          />
          <rect
            v-if="activeSlot"
            :x="activeSlot.x"
            y="0"
            :width="activeSlot.width"
            :height="chartHeight"
            class="fill-foreground/5"
            aria-hidden="true"
          />
          <rect
            v-for="rect in rects"
            :key="rect.series + ':' + rect.index"
            :x="rect.x"
            :y="rect.y"
            :width="rect.width"
            :height="rect.height"
            :class="[
              paletteAt(rect.series).fill,
              activeIndex !== null && activeIndex !== rect.index ? 'opacity-40' : 'opacity-100',
              'transition-opacity duration-150',
            ]"
          >
            <title>
              {{ labels[rect.index] }} · {{ series[rect.series]!.label }}:
              {{ show(series[rect.series]!.values[rect.index] ?? 0) }}
            </title>
          </rect>
          <rect
            v-for="(entry, index) in labels"
            :key="'hit:' + index + ':' + entry"
            :x="barSlotBounds(labels.length, index).x"
            y="0"
            :width="barSlotBounds(labels.length, index).width"
            :height="chartHeight"
            class="cursor-pointer fill-transparent outline-none focus-visible:fill-foreground/10"
            tabindex="0"
            role="group"
            :aria-label="slotAriaLabel(index)"
            @pointerenter="hoveredIndex = index"
            @pointermove="hoveredIndex = index"
            @focus="focusedIndex = index"
            @blur="onSlotBlur(index)"
            @click="focusedIndex = index"
          />
        </svg>
        <div class="mt-1 flex text-[0.65rem] text-muted-foreground" aria-hidden="true">
          <span
            v-for="(entry, index) in labels"
            :key="index + ':' + entry"
            class="flex min-w-0 flex-1 justify-center px-0.5"
          >
            <span
              v-if="tickSet.has(index)"
              :class="[
                labels.length <= 6 ? 'truncate' : 'whitespace-nowrap',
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
