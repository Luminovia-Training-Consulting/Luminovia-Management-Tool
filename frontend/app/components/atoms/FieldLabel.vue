<script setup lang="ts">
import { computed, type HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ label: string; hint?: string; class?: HTMLAttributes['class'] }>()
const hasCustomGap = computed(() => /(?:^|\s)gap-/.test(cn(props.class)))
</script>
<template>
  <label
    :class="
      cn(
        'grid min-w-0 content-start text-sm font-medium leading-normal peer-disabled:cursor-not-allowed peer-disabled:opacity-70',
        !hasCustomGap && 'gap-1.5',
        props.class,
      )
    "
  >
    <span>{{ label }}</span>
    <slot />
    <span v-if="hint" class="text-xs font-normal text-muted-foreground">{{ hint }}</span>
  </label>
</template>
