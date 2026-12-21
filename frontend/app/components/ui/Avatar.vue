<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { AvatarFallback, AvatarImage, AvatarRoot } from 'reka-ui'
import { cva, type VariantProps } from 'class-variance-authority'
import { cn } from '~/lib/utils'

const variants = cva(
  'relative inline-flex shrink-0 items-center justify-center overflow-hidden rounded-full border border-hairline bg-secondary font-medium text-secondary-foreground select-none',
  {
    variants: {
      size: {
        sm: 'size-8 text-xs',
        default: 'size-10 text-sm',
        lg: 'size-12 text-base',
      },
    },
    defaultVariants: { size: 'default' },
  },
)

const props = defineProps<{
  src?: string | null
  alt?: string
  fallback?: string
  size?: VariantProps<typeof variants>['size']
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <AvatarRoot :class="cn(variants({ size: props.size }), props.class)">
    <AvatarImage v-if="props.src" :src="props.src" :alt="props.alt ?? ''" class="size-full object-cover" />
    <AvatarFallback class="flex size-full items-center justify-center bg-secondary text-secondary-foreground">
      <slot>{{ props.fallback }}</slot>
    </AvatarFallback>
  </AvatarRoot>
</template>
