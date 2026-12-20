<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const variants = {
  default: 'bg-primary/10 text-primary',
  secondary: 'bg-secondary text-secondary-foreground',
  outline: 'border',
  destructive: 'bg-danger/10 text-danger',
  success: 'bg-success/10 text-success',
}
const props = defineProps<{ class?: HTMLAttributes['class']; variant?: keyof typeof variants }>()
</script>
<template>
  <span
    :class="
      cn(
        'inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium',
        variants[variant ?? 'default'],
        props.class,
      )
    "
    ><slot
  /></span>
</template>
