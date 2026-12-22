<script setup lang="ts">
import { Primitive } from 'reka-ui'
import { cva, type VariantProps } from 'class-variance-authority'
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const styles = cva(
  'inline-flex shrink-0 items-center justify-center gap-2 rounded-lg text-sm font-medium transition-all duration-150 active:scale-[0.98] motion-reduce:active:scale-100 select-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-canvas disabled:opacity-50 disabled:pointer-events-none [&_svg]:size-4 cursor-pointer',
  {
    variants: {
      variant: {
        default: 'bg-primary text-primary-foreground shadow-xs hover:bg-primary/90 hover:shadow-sm',
        secondary: 'bg-secondary text-secondary-foreground hover:bg-accent',
        ghost: 'hover:bg-accent/70 hover:text-accent-foreground',
        outline:
          'border border-hairline bg-card text-foreground shadow-2xs hover:border-input hover:bg-surface-muted',
        destructive:
          'bg-destructive text-destructive-foreground shadow-xs hover:bg-destructive/90 hover:shadow-sm',
        link: 'text-primary underline-offset-4 hover:underline',
      },
      size: {
        default: 'min-h-11 px-4 py-2',
        sm: 'min-h-9 px-3 text-xs',
        icon: 'size-11',
        lg: 'min-h-12 px-6',
      },
    },
    defaultVariants: { variant: 'default', size: 'default' },
  },
)
type V = VariantProps<typeof styles>
const props = defineProps<{
  variant?: V['variant']
  size?: V['size']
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
    :class="cn(styles({ variant, size }), props.class)"
    ><slot
  /></Primitive>
</template>
