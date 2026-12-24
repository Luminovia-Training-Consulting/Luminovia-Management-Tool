<script setup lang="ts">
import { computed } from 'vue'
import PortalToggleGroup from '~/components/atoms/PortalToggleGroup.vue'
import { pickText, type AppLocale } from '~/lib/i18n'

type Theme = 'light' | 'dark' | 'system'
const props = withDefaults(defineProps<{ modelValue: Theme; compact?: boolean; locale?: AppLocale }>(), {
  locale: 'de',
})
const emit = defineEmits<{ 'update:modelValue': [value: Theme] }>()

const choices = computed(
  () =>
    [
      { value: 'light', label: pickText(props.locale, 'Hell', 'Light'), icon: 'i-lucide-sun' },
      { value: 'dark', label: pickText(props.locale, 'Dunkel', 'Dark'), icon: 'i-lucide-moon' },
      { value: 'system', label: pickText(props.locale, 'System', 'System'), icon: 'i-lucide-monitor' },
    ] as const,
)

function select(value: unknown) {
  if (value === 'light' || value === 'dark' || value === 'system') emit('update:modelValue', value)
}
</script>

<template>
  <PortalToggleGroup
    type="single"
    :model-value="modelValue"
    :items="choices"
    :orientation="compact ? 'vertical' : 'horizontal'"
    :compact="compact"
    :label="pickText(locale, 'Farbschema', 'Color scheme')"
    :class="compact ? undefined : 'grid w-full grid-cols-3 flex-nowrap'"
    :item-class="compact ? undefined : 'min-w-0 shrink px-1.5 text-xs'"
    @update:model-value="select"
  />
</template>
