<script setup lang="ts">
import { computed, onBeforeUnmount, ref, type HTMLAttributes } from 'vue'
import { Check, Copy } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'

const props = withDefaults(
  defineProps<{
    value: string
    label?: string
    copiedLabel?: string
    variant?:
      | 'default'
      | 'secondary'
      | 'ghost'
      | 'outline'
      | 'destructive'
      | 'link'
      | 'tinted'
      | 'accent'
      | 'brand'
    size?: 'default' | 'sm' | 'icon' | 'icon-sm' | 'lg'
    shape?: 'default' | 'pill' | 'square'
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
  <Button
    type="button"
    :variant="props.variant"
    :size="props.iconOnly && props.size === 'sm' ? 'icon-sm' : props.size"
    :shape="props.shape"
    :disabled="props.disabled || !props.value"
    :aria-label="props.iconOnly ? currentLabel : undefined"
    :title="props.iconOnly ? currentLabel : undefined"
    :class="props.class"
    @click="copy"
  >
    <Check v-if="copied" class="text-success" aria-hidden="true" />
    <Copy v-else aria-hidden="true" />
    <span v-if="!props.iconOnly">{{ currentLabel }}</span>
    <span v-else class="sr-only" role="status" aria-live="polite">{{ copied ? props.copiedLabel : '' }}</span>
  </Button>
</template>
