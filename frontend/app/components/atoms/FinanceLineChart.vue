<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import FinanceChartFrame from '~/components/atoms/FinanceChartFrame.vue'
import {
  barSlotBounds,
  chartHeight,
  chartWidth,
  compactNumber,
  linePath,
  linePointX,
  linePoints,
  paletteAt,
  type ChartSeries,
} from '~/lib/finance-charts'
import {
  buildSlotAriaLabel,
  buildTickSets,
  clampSteppedIndex,
  computeChartAxis,
} from '~/lib/finance-chart-layout'

const props = defineProps<{
  label: string
  labels: readonly string[]
  series: readonly ChartSeries[]
  format?: (value: number) => string
}>()

const emit = defineEmits<{ selectIndex: [index: number] }>()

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

const axis = computed(() => computeChartAxis(props.series))
const lines = computed(() =>
  props.series.map((entry, index) => {
    const points = linePoints(
      entry.values,
      axis.value.bounds.max,
      chartWidth,
      chartHeight,
      axis.value.bounds.min,
    )
    return { entry, index, path: linePath(points), points }
  }),
)
const show = (value: number) => (props.format ?? compactNumber)(value)
const tickSets = computed(() => buildTickSets(props.labels.length))
const activeX = computed(() =>
  activeIndex.value !== null ? linePointX(props.labels.length, activeIndex.value) : null,
)

function hitBounds(index: number): { x: number; width: number } {
  const count = props.labels.length
  if (count <= 1) return { x: 0, width: chartWidth }
  const step = chartWidth / (count - 1)
  const start = Math.max(0, index * step - step / 2)
  const end = Math.min(chartWidth, index * step + step / 2)
  return { x: Math.round(start * 100) / 100, width: Math.round((end - start) * 100) / 100 }
}

function stepFocus(delta: number) {
  const next = clampSteppedIndex(props.labels.length, activeIndex.value, delta)
  if (next !== null) focusedIndex.value = next
}

function onSlotBlur(index: number) {
  if (focusedIndex.value === index) focusedIndex.value = null
}

function selectSlot(index: number) {
  focusedIndex.value = index
  emit('selectIndex', index)
}

function clearSelection() {
  hoveredIndex.value = null
  focusedIndex.value = null
}
</script>

<template>
  <FinanceChartFrame
    :label="label"
    :labels="labels"
    :series="series"
    :axis="axis"
    :active-index="activeIndex"
    :tick-sets="tickSets"
    :format="show"
    edge-aligned
    @pointer-leave="hoveredIndex = null"
    @step="stepFocus"
    @clear="clearSelection"
  >
    <line
      v-if="activeX !== null"
      :x1="activeX"
      :x2="activeX"
      y1="0"
      :y2="chartHeight"
      class="stroke-foreground/40"
      stroke-width="1"
      stroke-dasharray="3 3"
      vector-effect="non-scaling-stroke"
      aria-hidden="true"
    />
    <g v-for="line in lines" :key="line.entry.key">
      <path
        :d="line.path"
        fill="none"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        vector-effect="non-scaling-stroke"
        :class="paletteAt(line.index).stroke"
      />
      <template v-for="(point, at) in line.points" :key="at">
        <circle
          v-if="point"
          :cx="point.x"
          :cy="point.y"
          r="0.1"
          :stroke-width="activeIndex === at ? 10 : 6"
          stroke-linecap="round"
          vector-effect="non-scaling-stroke"
          :class="[
            (line.entry.values[at] ?? 0) < 0 ? 'stroke-danger' : paletteAt(line.index).stroke,
            'transition-[stroke-width] duration-150',
          ]"
        >
          <title>{{ labels[at] }} · {{ line.entry.label }}: {{ show(line.entry.values[at] ?? 0) }}</title>
        </circle>
      </template>
    </g>
    <rect
      v-for="(entry, index) in labels"
      :key="'hit:' + index + ':' + entry"
      :x="labels.length > 1 ? hitBounds(index).x : barSlotBounds(1, 0).x"
      y="0"
      :width="labels.length > 1 ? hitBounds(index).width : barSlotBounds(1, 0).width"
      :height="chartHeight"
      class="cursor-pointer fill-transparent outline-none focus-visible:fill-foreground/10"
      tabindex="0"
      role="group"
      :aria-label="buildSlotAriaLabel(labels, series, index, show)"
      @pointerenter="hoveredIndex = index"
      @pointermove="hoveredIndex = index"
      @focus="focusedIndex = index"
      @blur="onSlotBlur(index)"
      @click="selectSlot(index)"
      @keydown.enter.prevent="selectSlot(index)"
      @keydown.space.prevent="selectSlot(index)"
    />
  </FinanceChartFrame>
</template>
