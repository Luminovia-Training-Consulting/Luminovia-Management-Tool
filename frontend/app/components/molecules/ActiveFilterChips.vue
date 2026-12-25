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
  <Transition name="portal-fade">
    <div
      v-if="props.chips.length"
      role="group"
      :aria-label="props.ariaLabel"
      :class="cn('flex flex-wrap items-center gap-1.5', props.class)"
    >
      <TransitionGroup name="portal-chip">
        <UBadge
          v-for="chip in props.chips"
          :key="chip.key"
          as="span"
          color="neutral"
          variant="soft"
          class="inline-flex max-w-full items-center gap-1 rounded-full py-0 pr-0.5 pl-3 text-xs font-medium text-default ring-1 ring-inset ring-hairline/80 lg:py-0.5 lg:pr-1"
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
            class="size-11 min-h-11 shrink-0 rounded-full p-0 text-muted hover:text-foreground lg:size-6 lg:min-h-0"
            @click="emit('remove', chip.key)"
          />
        </UBadge>
      </TransitionGroup>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        :disabled="props.disabled"
        class="min-h-11 rounded-full text-muted hover:text-foreground lg:min-h-8"
        @click="emit('reset')"
      >
        {{ props.resetLabel }}
      </UButton>
    </div>
  </Transition>
</template>
