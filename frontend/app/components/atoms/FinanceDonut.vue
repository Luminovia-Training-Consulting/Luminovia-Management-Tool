<script setup lang="ts">
import { computed, ref } from 'vue'
import { compactNumber, donutSlices, paletteAt, type DonutSlice } from '~/lib/finance-charts'

const props = defineProps<{
  label: string
  entries: readonly { label: string; value: number }[]
  format?: (value: number) => string
}>()
const emit = defineEmits<{ selectSlice: [index: number, slice: DonutSlice] }>()

const slices = computed(() => donutSlices(props.entries))
const total = computed(() =>
  props.entries.reduce((sum, entry) => sum + (entry.value > 0 ? entry.value : 0), 0),
)
const activeIndex = ref<number | null>(null)
const activeSlice = computed(() => (activeIndex.value !== null ? slices.value[activeIndex.value] : undefined))
const show = (value: number) => (props.format ? props.format(value) : value.toLocaleString('de-DE'))
const centerText = computed(() =>
  activeSlice.value ? `${Math.round(activeSlice.value.share)} %` : compactNumber(total.value),
)

function selectSlice(index: number, slice: DonutSlice) {
  activeIndex.value = index
  emit('selectSlice', index, slice)
}
</script>

<template>
  <figure class="space-y-2" role="group" :aria-label="label" @pointerleave="activeIndex = null">
    <div
      class="flex min-h-6 flex-wrap items-center gap-x-2 rounded-lg border border-hairline bg-surface-muted/50 px-2 py-0.5 text-xs tabular-nums"
      aria-live="polite"
    >
      <template v-if="activeSlice">
        <span
          :class="['size-2 shrink-0 rounded-xs', paletteAt(activeIndex ?? 0).swatch]"
          aria-hidden="true"
        />
        <span class="text-muted-foreground">{{ activeSlice.label }}:</span>
        <strong class="font-semibold text-foreground">{{ show(activeSlice.value) }}</strong>
        <span class="text-muted-foreground">({{ Math.round(activeSlice.share) }} %)</span>
      </template>
      <span v-else class="text-muted-foreground">Gesamt: {{ show(total) }}</span>
    </div>
    <div class="flex flex-wrap items-center gap-4">
      <span class="relative inline-grid size-32 shrink-0 place-items-center">
        <svg
          viewBox="0 0 36 36"
          fill="none"
          role="img"
          :aria-label="label"
          class="absolute inset-0 size-full -rotate-90"
        >
          <circle cx="18" cy="18" r="15.5" stroke-width="5" class="stroke-muted-foreground/20" />
          <circle
            v-for="(slice, index) in slices"
            :key="slice.label"
            cx="18"
            cy="18"
            r="15.5"
            stroke-width="5"
            pathLength="100"
            tabindex="0"
            :aria-label="`${slice.label}: ${show(slice.value)} (${Math.round(slice.share)} %)`"
            :stroke-dasharray="Math.max(slice.dash - (slices.length > 1 ? 0.6 : 0), 0.1) + ' 100'"
            :stroke-dashoffset="-slice.offset"
            :class="[
              paletteAt(index).stroke,
              activeIndex !== null && activeIndex !== index ? 'opacity-35' : 'opacity-100',
              'cursor-pointer transition-opacity duration-150 focus:outline-none',
            ]"
            @pointerenter="activeIndex = index"
            @focus="activeIndex = index"
            @blur="activeIndex = activeIndex === index ? null : activeIndex"
            @click="selectSlice(index, slice)"
            @keydown.enter.prevent="selectSlice(index, slice)"
            @keydown.space.prevent="selectSlice(index, slice)"
          >
            <title>{{ slice.label }}: {{ show(slice.value) }} ({{ Math.round(slice.share) }} %)</title>
          </circle>
        </svg>
        <strong
          class="pointer-events-none max-w-[4.75rem] truncate px-1 text-center text-sm font-semibold tabular-nums"
          :title="show(activeSlice ? activeSlice.value : total)"
        >
          {{ centerText }}
        </strong>
      </span>
      <ul class="grid min-w-0 flex-1 gap-1.5 text-sm">
        <li
          v-for="(slice, index) in slices"
          :key="slice.label"
          class="flex cursor-pointer flex-wrap items-center gap-x-2 gap-y-0.5 rounded-md px-1 py-0.5 transition-colors hover:bg-surface-muted/60"
          :class="activeIndex === index ? 'bg-surface-muted/80' : ''"
          tabindex="0"
          @pointerenter="activeIndex = index"
          @focus="activeIndex = index"
          @blur="activeIndex = activeIndex === index ? null : activeIndex"
          @click="selectSlice(index, slice)"
          @keydown.enter.prevent="selectSlice(index, slice)"
          @keydown.space.prevent="selectSlice(index, slice)"
        >
          <span :class="['size-2.5 shrink-0 rounded-sm', paletteAt(index).swatch]" aria-hidden="true" />
          <span class="text-muted-foreground">{{ slice.label }}</span>
          <strong class="tabular-nums">{{ show(slice.value) }}</strong>
          <span class="text-xs text-muted-foreground tabular-nums">{{ Math.round(slice.share) }} %</span>
        </li>
      </ul>
    </div>
  </figure>
</template>
