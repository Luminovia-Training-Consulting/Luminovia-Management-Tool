<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

const props = defineProps<{
  label: string
  value?: string | number | null
  mono?: boolean
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <div :class="cn('min-w-0 space-y-0.5', props.class)">
    <dt class="text-xs font-medium text-muted-foreground wrap-anywhere">{{ label }}</dt>
    <dd :class="cn('text-sm break-words', mono && 'font-mono text-xs tabular-nums')">
      <slot>{{ value ?? '—' }}</slot>
    </dd>
  </div>
</template>
