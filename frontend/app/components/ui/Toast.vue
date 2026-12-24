<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { X } from 'lucide-vue-next'
import { cva, type VariantProps } from 'class-variance-authority'
import Button from './Button.vue'
import { cn } from '~/lib/utils'

const variants = cva(
  'flex items-start gap-3 rounded-xl border p-3.5 text-sm leading-relaxed shadow-lg ring-1 ring-hairline/60 wrap-anywhere',
  {
    variants: {
      variant: {
        info: 'border-info/40 bg-elevated text-info',
        success: 'border-success/40 bg-elevated text-success',
        warning: 'border-warning/40 bg-elevated text-warning',
        danger: 'border-danger/40 bg-elevated text-danger',
      },
    },
    defaultVariants: { variant: 'info' },
  },
)

export type ToastVariant = NonNullable<VariantProps<typeof variants>['variant']>

const props = withDefaults(
  defineProps<{
    variant?: ToastVariant
    title?: string
    message?: string
    dismissible?: boolean
    closeLabel?: string
    class?: HTMLAttributes['class']
  }>(),
  { variant: 'info', dismissible: false, closeLabel: 'Meldung schließen' },
)
const emit = defineEmits<{ dismiss: [] }>()
</script>

<template>
  <div
    :role="props.variant === 'danger' || props.variant === 'warning' ? 'alert' : 'status'"
    :class="cn(variants({ variant: props.variant }), props.class)"
  >
    <div class="min-w-0 flex-1 space-y-0.5">
      <p v-if="props.title" class="font-semibold text-foreground">{{ props.title }}</p>
      <div class="text-sm text-foreground/90">
        <slot>{{ props.message }}</slot>
      </div>
    </div>
    <Button
      v-if="props.dismissible"
      type="button"
      size="icon"
      variant="ghost"
      :aria-label="props.closeLabel"
      class="-mt-1 -mr-1 size-8 shrink-0 text-muted-foreground"
      @click="emit('dismiss')"
    >
      <X class="size-4" aria-hidden="true" />
    </Button>
  </div>
</template>
