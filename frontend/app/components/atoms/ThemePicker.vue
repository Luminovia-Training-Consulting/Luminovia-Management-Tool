<script setup lang="ts">
import { Monitor, Moon, Sun } from 'lucide-vue-next'
import ToggleGroup from '~/components/ui/ToggleGroup.vue'

type Theme = 'light' | 'dark' | 'system'
defineProps<{ modelValue: Theme; compact?: boolean }>()
const emit = defineEmits<{ 'update:modelValue': [value: Theme] }>()

const choices = [
  { value: 'light', label: 'Hell', icon: Sun },
  { value: 'dark', label: 'Dunkel', icon: Moon },
  { value: 'system', label: 'System', icon: Monitor },
] as const

function select(value: unknown) {
  if (value === 'light' || value === 'dark' || value === 'system') emit('update:modelValue', value)
}
</script>

<template>
  <ToggleGroup
    type="single"
    :model-value="modelValue"
    :items="choices"
    :orientation="compact ? 'vertical' : 'horizontal'"
    :compact="compact"
    label="Farbschema"
    @update:model-value="select"
  />
</template>
