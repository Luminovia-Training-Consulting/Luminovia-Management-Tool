<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cva, type VariantProps } from 'class-variance-authority'
import { cn } from '~/lib/utils'
const variants = cva(
  'inline-flex max-w-full items-center gap-1 rounded-full px-2.5 py-1 text-left text-xs font-semibold leading-tight whitespace-normal wrap-anywhere transition-colors duration-150',
  {
    variants: {
      variant: {
        default: 'bg-primary/15 text-primary ring-1 ring-inset ring-primary/25',
        secondary: 'bg-secondary text-secondary-foreground ring-1 ring-inset ring-hairline/80',
        outline: 'border border-hairline text-foreground',
        /** Muted outline pill, e.g. "Online". */
        neutral: 'bg-transparent text-muted-foreground ring-1 ring-inset ring-input/70',
        destructive: 'bg-danger/15 text-danger ring-1 ring-inset ring-danger/30',
        danger: 'bg-danger/15 text-danger ring-1 ring-inset ring-danger/30',
        success: 'bg-success/15 text-success ring-1 ring-inset ring-success/30',
        warning: 'bg-warning/15 text-warning ring-1 ring-inset ring-warning/30',
        info: 'bg-info/15 text-info ring-1 ring-inset ring-info/30',
        /** Uses the surrounding `--tone` (set via Card accent or a tone-* class). */
        tone: 'bg-tone/15 text-tone ring-1 ring-inset ring-tone/30',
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
