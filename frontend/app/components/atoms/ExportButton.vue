<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { computed } from 'vue'
import { cn } from '~/lib/utils'

export type ExportFormat = 'csv' | 'json' | 'pdf' | 'xlsx' | 'ics' | 'print'

type ButtonVariant =
  | 'default'
  | 'secondary'
  | 'ghost'
  | 'outline'
  | 'destructive'
  | 'link'
  | 'tinted'
  | 'accent'
  | 'brand'
type ButtonSize = 'default' | 'sm' | 'icon' | 'lg'
type ButtonShape = 'default' | 'pill' | 'square'

type NuxtButtonStyle = {
  color: 'primary' | 'neutral' | 'error'
  variant: 'solid' | 'soft' | 'ghost' | 'outline' | 'link'
  class?: string
}

const variantStyles: Record<ButtonVariant, NuxtButtonStyle> = {
  default: { color: 'primary', variant: 'solid' },
  secondary: { color: 'neutral', variant: 'soft' },
  ghost: { color: 'neutral', variant: 'ghost' },
  outline: { color: 'neutral', variant: 'outline' },
  destructive: { color: 'error', variant: 'solid' },
  link: { color: 'primary', variant: 'link' },
  tinted: { color: 'primary', variant: 'soft', class: 'ring-1 ring-inset ring-primary/25' },
  accent: {
    color: 'neutral',
    variant: 'outline',
    class:
      'border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20',
  },
  brand: {
    color: 'primary',
    variant: 'solid',
    class:
      'bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110',
  },
}

const shapeClasses: Record<ButtonShape, string | undefined> = {
  default: undefined,
  pill: 'rounded-full',
  square: 'rounded-md',
}

const icons: Record<ExportFormat, string> = {
  csv: 'i-lucide-file-spreadsheet',
  json: 'i-lucide-file-json',
  pdf: 'i-lucide-file-text',
  xlsx: 'i-lucide-file-spreadsheet',
  ics: 'i-lucide-calendar',
  print: 'i-lucide-printer',
}

const props = withDefaults(
  defineProps<{
    format?: ExportFormat
    variant?: ButtonVariant
    size?: ButtonSize
    shape?: ButtonShape
    disabled?: boolean
    loading?: boolean
    class?: HTMLAttributes['class']
  }>(),
  {
    variant: 'outline',
    size: 'sm',
    shape: 'pill',
    disabled: false,
    loading: false,
  },
)

const icon = computed(() => (props.format ? icons[props.format] : 'i-lucide-download'))
const buttonStyle = computed(() => variantStyles[props.variant])
const buttonSize = computed<'sm' | 'md' | 'lg'>(() => {
  if (props.size === 'default') return 'md'
  if (props.size === 'lg') return 'lg'
  return 'sm'
})
</script>

<template>
  <UButton
    type="button"
    :color="buttonStyle.color"
    :variant="buttonStyle.variant"
    :size="buttonSize"
    :square="props.size === 'icon'"
    :disabled="props.disabled || props.loading"
    :aria-busy="props.loading || undefined"
    :class="cn(buttonStyle.class, shapeClasses[props.shape], props.class)"
  >
    <UIcon
      :name="props.loading ? 'i-lucide-loader-circle' : icon"
      :class="cn('size-4 shrink-0', props.loading && 'motion-safe:animate-spin')"
      aria-hidden="true"
    />
    <slot />
  </UButton>
</template>
