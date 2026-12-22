<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cva, type VariantProps } from 'class-variance-authority'
import { cn } from '~/lib/utils'

const variants = cva('rounded-xl border px-4 py-3 text-sm leading-relaxed shadow-2xs wrap-anywhere', {
  variants: {
    tone: {
      default: 'border-hairline bg-card text-foreground',
      info: 'border-info/40 bg-info/10 text-info',
      success: 'border-success/40 bg-success/10 text-success',
      warning: 'border-warning/40 bg-warning/10 text-warning',
      destructive: 'border-danger/40 bg-danger/10 text-danger',
    },
  },
  defaultVariants: {
    tone: 'default',
  },
})

export type AlertTone = NonNullable<VariantProps<typeof variants>['tone']>

const props = defineProps<{
  tone?: VariantProps<typeof variants>['tone']
  role?: 'status' | 'alert'
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <div
    :role="props.role ?? (props.tone === 'destructive' ? 'alert' : 'status')"
    :class="cn(variants({ tone: props.tone }), props.class)"
  >
    <slot />
  </div>
</template>
