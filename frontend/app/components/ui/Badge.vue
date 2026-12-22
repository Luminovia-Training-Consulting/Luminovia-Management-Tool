<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cva, type VariantProps } from 'class-variance-authority'
import { cn } from '~/lib/utils'
const variants = cva(
  'inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium whitespace-nowrap leading-none transition-colors duration-150',
  {
    variants: {
      variant: {
        default: 'bg-primary/10 text-primary ring-1 ring-inset ring-primary/20',
        secondary: 'bg-secondary text-secondary-foreground ring-1 ring-inset ring-hairline/80',
        outline: 'border border-hairline text-foreground',
        destructive: 'bg-danger/10 text-danger ring-1 ring-inset ring-danger/25',
        success: 'bg-success/10 text-success ring-1 ring-inset ring-success/25',
        warning: 'bg-warning/10 text-warning ring-1 ring-inset ring-warning/25',
        info: 'bg-info/10 text-info ring-1 ring-inset ring-info/25',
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
