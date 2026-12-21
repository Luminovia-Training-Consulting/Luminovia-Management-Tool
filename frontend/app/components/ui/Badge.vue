<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cva, type VariantProps } from 'class-variance-authority'
import { cn } from '~/lib/utils'
const variants = cva(
  'inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium transition-colors duration-150',
  {
    variants: {
      variant: {
        default: 'bg-primary/10 text-primary',
        secondary: 'bg-secondary text-secondary-foreground',
        outline: 'border border-hairline text-foreground',
        destructive: 'bg-danger/10 text-danger',
        success: 'bg-success/10 text-success',
        warning: 'bg-warning/10 text-warning',
        info: 'bg-info/10 text-info',
      },
    },
    defaultVariants: {
      variant: 'default',
    },
  },
)
type BadgeVariants = VariantProps<typeof variants>
const props = defineProps<{ class?: HTMLAttributes['class']; variant?: BadgeVariants['variant'] }>()
</script>
<template>
  <span :class="cn(variants({ variant: props.variant }), props.class)"><slot /></span>
</template>
