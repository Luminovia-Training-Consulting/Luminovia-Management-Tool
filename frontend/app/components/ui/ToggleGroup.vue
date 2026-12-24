<script setup lang="ts">
import type { Component, HTMLAttributes } from 'vue'
import { ToggleGroupItem, ToggleGroupRoot } from 'reka-ui'
import Button from './Button.vue'
import { cn } from '~/lib/utils'

export interface ToggleGroupChoice {
  value: string
  label: string
  icon?: Component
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

function onUpdate(value: unknown) {
  if (props.type === 'single' && !props.allowDeselect && (value === undefined || value === '')) return
  emit('update:modelValue', value)
}
</script>

<template>
  <ToggleGroupRoot
    :type="props.type"
    :model-value="props.modelValue"
    :orientation="props.orientation"
    :disabled="props.disabled"
    :aria-label="props.label"
    :class="
      cn(
        'flex max-w-full flex-wrap gap-1 rounded-2xl border border-hairline bg-canvas/70 p-1',
        props.orientation === 'vertical' && 'flex-col',
        props.class,
      )
    "
    @update:model-value="onUpdate"
  >
    <ToggleGroupItem
      v-for="item in props.items"
      :key="item.value"
      :value="item.value"
      :disabled="item.disabled"
      as-child
    >
      <Button
        type="button"
        size="sm"
        variant="ghost"
        :aria-label="item.label"
        :title="item.label"
        :class="
          cn(
            'min-h-10 gap-1.5 px-2 text-xs text-muted-foreground lg:min-h-8',
            'rounded-xl data-[state=on]:bg-primary data-[state=on]:text-primary-foreground data-[state=on]:shadow-sm data-[state=on]:hover:bg-primary data-[state=on]:hover:text-primary-foreground',
            props.compact ? 'w-8 px-1' : 'flex-1',
            props.itemClass,
          )
        "
      >
        <slot name="item" :item="item">
          <component :is="item.icon" v-if="item.icon" class="size-4" aria-hidden="true" />
          <span v-if="!props.compact">{{ item.label }}</span>
        </slot>
      </Button>
    </ToggleGroupItem>
  </ToggleGroupRoot>
</template>
