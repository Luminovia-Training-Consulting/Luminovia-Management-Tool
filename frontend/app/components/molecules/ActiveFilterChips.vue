<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { X } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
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
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        shape="pill"
        :disabled="props.disabled"
        :aria-label="`Filter entfernen: ${chip.label}`"
        class="size-6 shrink-0 text-muted-foreground hover:text-foreground"
        @click="emit('remove', chip.key)"
      >
        <X class="size-3.5" aria-hidden="true" />
      </Button>
    </span>
    <Button
      type="button"
      variant="ghost"
      size="sm"
      shape="pill"
      :disabled="props.disabled"
      class="text-muted-foreground hover:text-foreground"
      @click="emit('reset')"
    >
      {{ props.resetLabel }}
    </Button>
  </div>
</template>
