<script setup lang="ts">
import { computed, onBeforeUnmount, ref, type HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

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
type ButtonSize = 'default' | 'sm' | 'icon' | 'icon-sm' | 'lg'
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

const props = withDefaults(
  defineProps<{
    value: string
    label?: string
    copiedLabel?: string
    variant?: ButtonVariant
    size?: ButtonSize
    shape?: ButtonShape
    iconOnly?: boolean
    disabled?: boolean
    class?: HTMLAttributes['class']
  }>(),
  {
    label: 'Kopieren',
    copiedLabel: 'Kopiert',
    variant: 'ghost',
    size: 'sm',
    shape: 'pill',
    iconOnly: false,
    disabled: false,
  },
)

const emit = defineEmits<{
  copied: [value: string]
  copyError: [error: unknown]
}>()

const copied = ref(false)
let resetTimer: ReturnType<typeof setTimeout> | undefined

function clearTimer() {
  if (resetTimer !== undefined) {
    clearTimeout(resetTimer)
    resetTimer = undefined
  }
}

onBeforeUnmount(() => {
  clearTimer()
})

const currentLabel = computed(() => (copied.value ? props.copiedLabel : props.label))
const buttonStyle = computed(() => variantStyles[props.variant])
const buttonSize = computed<'sm' | 'md' | 'lg'>(() => {
  if (props.size === 'default') return 'md'
  if (props.size === 'lg') return 'lg'
  return 'sm'
})
const isSquare = computed(
  () => (props.iconOnly && props.size === 'sm') || props.size === 'icon' || props.size === 'icon-sm',
)

async function copy() {
  if (props.disabled || !props.value) return
  if (typeof window === 'undefined' || !navigator.clipboard?.writeText) {
    emit('copyError', new Error('Clipboard API unavailable'))
    return
  }
  try {
    await navigator.clipboard.writeText(props.value)
    copied.value = true
    emit('copied', props.value)
    clearTimer()
    resetTimer = setTimeout(() => {
      copied.value = false
      resetTimer = undefined
    }, 2000)
  } catch (error) {
    emit('copyError', error)
  }
}
</script>

<template>
  <UButton
    type="button"
    :color="buttonStyle.color"
    :variant="buttonStyle.variant"
    :size="buttonSize"
    :square="isSquare"
    :disabled="props.disabled || !props.value"
    :aria-label="props.iconOnly ? currentLabel : undefined"
    :title="props.iconOnly ? currentLabel : undefined"
    :class="cn(buttonStyle.class, shapeClasses[props.shape], props.class)"
    @click="copy"
  >
    <UIcon
      :name="copied ? 'i-lucide-check' : 'i-lucide-copy'"
      :class="cn('size-4 shrink-0', copied && 'text-success')"
      aria-hidden="true"
    />
    <span v-if="!props.iconOnly">{{ currentLabel }}</span>
    <span v-else class="sr-only" role="status" aria-live="polite">{{ copied ? props.copiedLabel : '' }}</span>
  </UButton>
</template>
