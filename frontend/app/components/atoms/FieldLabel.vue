<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ label: string; hint?: string; class?: HTMLAttributes['class'] }>()
</script>
<template>
  <label :class="cn('grid min-w-0 content-start gap-1.5 text-sm font-medium', props.class)">
    <span>{{ label }}</span>
    <slot />
    <span v-if="hint" class="text-xs font-normal text-muted-foreground">{{ hint }}</span>
  </label>
</template>
