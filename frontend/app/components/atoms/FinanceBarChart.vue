<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import FinanceChartFrame from '~/components/atoms/FinanceChartFrame.vue'
import {
  barRects,
  barSlotBounds,
  chartHeight,
  chartWidth,
  compactNumber,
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
const rects = computed(() =>
  barRects(
    props.series,
    props.labels.length,
    axis.value.bounds.max,
    chartWidth,
    chartHeight,
    axis.value.bounds.min,
  ),
)
const tickSets = computed(() => buildTickSets(props.labels.length))
const activeSlot = computed(() =>
  activeIndex.value !== null ? barSlotBounds(props.labels.length, activeIndex.value) : null,
)
const show = (value: number) => (props.format ?? compactNumber)(value)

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
    @pointer-leave="hoveredIndex = null"
    @step="stepFocus"
    @clear="clearSelection"
  >
    <rect
      v-if="activeSlot"
      :x="activeSlot.x"
      y="0"
      :width="activeSlot.width"
      :height="chartHeight"
      class="fill-foreground/8"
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
        (series[rect.series]!.values[rect.index] ?? 0) < 0 ? 'fill-danger' : paletteAt(rect.series).fill,
        activeIndex !== null && activeIndex !== rect.index ? 'opacity-35' : 'opacity-100',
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
