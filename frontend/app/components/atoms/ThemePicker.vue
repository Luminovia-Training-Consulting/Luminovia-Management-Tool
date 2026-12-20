<script setup lang="ts">
import { Monitor, Moon, Sun } from 'lucide-vue-next'
import { ToggleGroupItem, ToggleGroupRoot } from 'reka-ui'
import Button from '~/components/ui/Button.vue'
import { cn } from '~/lib/utils'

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
  <ToggleGroupRoot
    type="single"
    :model-value="modelValue"
    :orientation="compact ? 'vertical' : 'horizontal'"
    aria-label="Farbschema"
    :class="cn('flex gap-1 rounded-xl border border-hairline bg-canvas p-1', compact && 'flex-col')"
    @update:model-value="select"
  >
    <ToggleGroupItem v-for="choice in choices" :key="choice.value" :value="choice.value" as-child>
      <Button
        type="button"
        size="sm"
        variant="ghost"
        :aria-label="choice.label"
        :title="choice.label"
        :class="
          cn(
            'min-h-10 gap-1.5 px-1 text-xs text-muted-foreground lg:min-h-8',
            'data-[state=on]:bg-elevated data-[state=on]:text-foreground data-[state=on]:shadow-sm',
            compact ? 'w-8' : 'flex-1',
          )
        "
      >
        <component :is="choice.icon" class="size-4" aria-hidden="true" />
        <span v-if="!compact">{{ choice.label }}</span>
      </Button>
    </ToggleGroupItem>
  </ToggleGroupRoot>
</template>
