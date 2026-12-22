<script setup lang="ts">
import { computed } from 'vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{ value: number; label: string; strokeClass?: string; size?: 'sm' | 'md' | 'lg' }>(),
  { strokeClass: 'stroke-primary', size: 'md' },
)
const percent = computed(() =>
  Number.isFinite(props.value) ? Math.min(100, Math.max(0, Math.round(props.value))) : 0,
)
const sizes = { sm: 'size-14 text-xs', md: 'size-20 text-sm', lg: 'size-24 text-base' }
</script>

<template>
  <span
    role="progressbar"
    :aria-label="label"
    aria-valuemin="0"
    aria-valuemax="100"
    :aria-valuenow="percent"
    :class="cn('relative inline-grid shrink-0 place-items-center', sizes[size])"
  >
    <svg viewBox="0 0 36 36" fill="none" aria-hidden="true" class="absolute inset-0 size-full -rotate-90">
      <circle cx="18" cy="18" r="15.5" stroke-width="3" class="stroke-hairline" />
      <circle
        v-if="percent > 0"
        cx="18"
        cy="18"
        r="15.5"
        stroke-width="3"
        stroke-linecap="round"
        pathLength="100"
        :stroke-dasharray="percent + ' 100'"
        :class="cn('transition-[stroke-dasharray] duration-500', strokeClass)"
      />
    </svg>
    <strong class="font-semibold tabular-nums">{{ percent }}%</strong>
  </span>
</template>
