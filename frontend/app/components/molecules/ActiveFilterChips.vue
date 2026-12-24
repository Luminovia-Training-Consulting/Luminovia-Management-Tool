<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

export interface ActiveFilterChip {
  key: string
  label: string
}

const props = withDefaults(
  defineProps<{
    chips: readonly ActiveFilterChip[]
    resetLabel?: string
    ariaLabel?: string
    disabled?: boolean
    class?: HTMLAttributes['class']
  }>(),
  {
    resetLabel: 'Filter zurücksetzen',
    ariaLabel: 'Aktive Filter',
    disabled: false,
  },
)

const emit = defineEmits<{
  remove: [key: string]
  reset: []
}>()
</script>

<template>
  <div
    v-if="props.chips.length"
    role="group"
    :aria-label="props.ariaLabel"
    :class="cn('flex flex-wrap items-center gap-1.5', props.class)"
  >
    <span
      v-for="chip in props.chips"
      :key="chip.key"
      class="inline-flex max-w-full items-center gap-1 rounded-full bg-secondary py-0.5 pr-1 pl-3 text-xs font-medium text-secondary-foreground ring-1 ring-inset ring-hairline/80"
    >
      <span class="min-w-0 wrap-anywhere">{{ chip.label }}</span>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        square
        icon="i-lucide-x"
        :disabled="props.disabled"
        :aria-label="`Filter entfernen: ${chip.label}`"
        class="min-h-0 size-6 shrink-0 rounded-full p-0 text-muted-foreground hover:text-foreground"
        @click="emit('remove', chip.key)"
      />
    </span>
    <UButton
      type="button"
      color="neutral"
      variant="ghost"
      size="sm"
      :disabled="props.disabled"
      class="rounded-full text-muted-foreground hover:text-foreground"
      @click="emit('reset')"
    >
      {{ props.resetLabel }}
    </UButton>
  </div>
</template>
