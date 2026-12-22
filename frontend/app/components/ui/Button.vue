<script setup lang="ts">
import { Primitive } from 'reka-ui'
import { cva, type VariantProps } from 'class-variance-authority'
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const styles = cva(
  'inline-flex shrink-0 items-center justify-center gap-2 text-sm font-semibold transition-all duration-150 active:scale-[0.98] motion-reduce:active:scale-100 select-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-canvas disabled:opacity-50 disabled:pointer-events-none [&_svg]:size-4 cursor-pointer',
  {
    variants: {
      variant: {
        default: 'bg-primary text-primary-foreground shadow-xs hover:bg-primary/90 hover:shadow-sm',
        secondary: 'bg-secondary text-secondary-foreground hover:bg-accent',
        ghost: 'hover:bg-accent/70 hover:text-accent-foreground',
        outline:
          'border border-hairline bg-surface-muted/60 text-foreground shadow-2xs hover:border-input hover:bg-surface-muted',
        destructive:
          'bg-destructive text-destructive-foreground shadow-xs hover:bg-destructive/90 hover:shadow-sm',
        link: 'text-primary underline-offset-4 hover:underline',
        /** Soft primary tint, e.g. round header and "open" icon buttons. */
        tinted: 'bg-primary/15 text-primary ring-1 ring-inset ring-primary/25 hover:bg-primary/25',
        /** Peach accent outline for secondary calls to action ("Bereich öffnen"). */
        accent:
          'border border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20',
        /** Brand gradient for prominent hero actions. */
        brand:
          'bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110',
      },
      size: {
        default: 'min-h-11 px-4 py-2',
        sm: 'min-h-9 px-3 text-xs',
        icon: 'size-11',
        'icon-sm': 'size-9',
        lg: 'min-h-12 px-6 text-base',
      },
      shape: {
        default: 'rounded-lg',
        pill: 'rounded-full',
        square: 'rounded-md',
      },
    },
    defaultVariants: { variant: 'default', size: 'default', shape: 'default' },
  },
)
type V = VariantProps<typeof styles>
const props = defineProps<{
  variant?: V['variant']
  size?: V['size']
  /** `pill` gives rounded-full (combine with size="icon" for round icon buttons). */
  shape?: V['shape']
  asChild?: boolean
  type?: 'button' | 'submit' | 'reset'
  class?: HTMLAttributes['class']
}>()
</script>
<template>
  <Primitive
    as="button"
    :as-child="asChild"
    :type="asChild ? undefined : (type ?? 'button')"
    :class="cn(styles({ variant, size, shape }), props.class)"
    ><slot
  /></Primitive>
</template>
