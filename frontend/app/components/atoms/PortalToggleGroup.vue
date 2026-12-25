<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

export interface ToggleGroupChoice {
  value: string
  label: string
  icon?: string
  disabled?: boolean
}

const props = withDefaults(
  defineProps<{
    modelValue?: string | string[]
    items: readonly ToggleGroupChoice[]
    type?: 'single' | 'multiple'
    orientation?: 'horizontal' | 'vertical'
    label?: string
    compact?: boolean
    disabled?: boolean
    allowDeselect?: boolean
    class?: HTMLAttributes['class']
    itemClass?: HTMLAttributes['class']
  }>(),
  { type: 'single', orientation: 'horizontal', compact: false, disabled: false, allowDeselect: false },
)

const emit = defineEmits<{ 'update:modelValue': [value: unknown] }>()

function isSelected(value: string): boolean {
  if (props.type === 'multiple') {
    return Array.isArray(props.modelValue) && props.modelValue.includes(value)
  }
  return props.modelValue === value
}

function toggle(item: ToggleGroupChoice) {
  if (props.disabled || item.disabled) return
  if (props.type === 'multiple') {
    const current = Array.isArray(props.modelValue) ? props.modelValue : []
    const next = current.includes(item.value)
      ? current.filter((entry) => entry !== item.value)
      : [...current, item.value]
    emit('update:modelValue', next)
    return
  }
  if (props.modelValue === item.value) {
    if (props.allowDeselect) emit('update:modelValue', undefined)
    return
  }
  emit('update:modelValue', item.value)
}
</script>

<template>
  <UFieldGroup
    :orientation="props.orientation"
    :role="props.type === 'single' ? 'radiogroup' : 'group'"
    :aria-label="props.label"
    :class="
      cn(
        'flex max-w-full flex-wrap gap-1 rounded-2xl border border-hairline bg-canvas/70 p-1',
        props.orientation === 'vertical' && 'flex-col',
        props.class,
      )
    "
  >
    <UButton
      v-for="item in props.items"
      :key="item.value"
      type="button"
      size="sm"
      :color="isSelected(item.value) ? 'primary' : 'neutral'"
      :variant="isSelected(item.value) ? 'solid' : 'ghost'"
      :disabled="props.disabled || item.disabled"
      :role="props.type === 'single' ? 'radio' : undefined"
      :aria-checked="props.type === 'single' ? isSelected(item.value) : undefined"
      :aria-pressed="props.type === 'multiple' ? isSelected(item.value) : undefined"
      :aria-label="item.label"
      :title="item.label"
      :data-state="isSelected(item.value) ? 'on' : 'off'"
      :class="
        cn(
          'min-h-11 gap-1.5 rounded-xl px-2 text-xs lg:min-h-8',
          isSelected(item.value) ? 'shadow-sm' : 'text-muted',
          props.compact ? 'min-w-11 justify-center px-1 lg:w-8 lg:min-w-0' : 'flex-1 justify-center',
          props.itemClass,
        )
      "
      @click="toggle(item)"
    >
      <slot name="item" :item="item">
        <UIcon v-if="item.icon" :name="item.icon" class="size-4 shrink-0" aria-hidden="true" />
        <span v-if="!props.compact">{{ item.label }}</span>
      </slot>
    </UButton>
  </UFieldGroup>
</template>
