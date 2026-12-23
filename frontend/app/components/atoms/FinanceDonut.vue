<script setup lang="ts">
import { computed } from 'vue'
import { donutSlices, paletteAt } from '~/lib/finance-charts'

const props = defineProps<{
  label: string
  entries: readonly { label: string; value: number }[]
  format?: (value: number) => string
}>()
const slices = computed(() => donutSlices(props.entries))
const total = computed(() =>
  props.entries.reduce((sum, entry) => sum + (entry.value > 0 ? entry.value : 0), 0),
)
const show = (value: number) => (props.format ? props.format(value) : value.toLocaleString('de-DE'))
</script>

<template>
  <figure class="flex flex-wrap items-center gap-4" role="group" :aria-label="label">
    <span class="relative inline-grid size-32 shrink-0 place-items-center">
      <svg
        viewBox="0 0 36 36"
        fill="none"
        role="img"
        :aria-label="label"
        class="absolute inset-0 size-full -rotate-90"
      >
        <circle cx="18" cy="18" r="15.5" stroke-width="5" class="stroke-hairline" />
        <circle
          v-for="(slice, index) in slices"
          :key="slice.label"
          cx="18"
          cy="18"
          r="15.5"
          stroke-width="5"
          pathLength="100"
          :stroke-dasharray="Math.max(slice.dash - (slices.length > 1 ? 0.6 : 0), 0.1) + ' 100'"
          :stroke-dashoffset="-slice.offset"
          :class="paletteAt(index).stroke"
        >
          <title>{{ slice.label }}: {{ show(slice.value) }}</title>
        </circle>
      </svg>
      <strong class="text-lg font-semibold tabular-nums">{{ show(total) }}</strong>
    </span>
    <ul class="grid gap-1.5 text-sm">
      <li v-for="(slice, index) in slices" :key="slice.label" class="flex items-center gap-2">
        <span :class="['size-2.5 rounded-sm', paletteAt(index).swatch]" aria-hidden="true" />
        <span class="text-muted-foreground">{{ slice.label }}</span>
        <strong class="tabular-nums">{{ show(slice.value) }}</strong>
        <span class="text-xs text-muted-foreground tabular-nums">{{ Math.round(slice.share) }} %</span>
      </li>
    </ul>
  </figure>
</template>
