<script setup lang="ts">
import { ref, watch, type HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    label?: string
    open?: boolean
    defaultOpen?: boolean
    disabled?: boolean
    class?: HTMLAttributes['class']
    triggerClass?: HTMLAttributes['class']
    contentClass?: HTMLAttributes['class']
  }>(),
  { open: undefined, defaultOpen: false },
)

const emit = defineEmits<{
  'update:open': [value: boolean]
  toggle: [value: boolean]
}>()

const localOpen = ref(props.open ?? props.defaultOpen)

watch(
  () => props.open,
  (value) => {
    if (value !== undefined) localOpen.value = value
  },
)

function onUpdateOpen(value: boolean) {
  localOpen.value = value
  emit('update:open', value)
  emit('toggle', value)
}
</script>

<template>
  <UCollapsible
    :open="localOpen"
    :disabled="props.disabled"
    :class="
      cn(
        'min-w-0 rounded-xl border border-hairline bg-default shadow-2xs transition-colors hover:border-input/80',
        props.class,
      )
    "
    @update:open="onUpdateOpen"
  >
    <UButton
      color="neutral"
      variant="ghost"
      :class="
        cn('h-auto min-h-11 w-full justify-start gap-3 rounded-xl px-4 py-3.5 text-left', props.triggerClass)
      "
    >
      <slot name="icon" />
      <span class="min-w-0 flex-1 wrap-anywhere"><slot name="summary">{{ props.label }}</slot></span>
      <UIcon
        name="i-lucide-chevron-down"
        class="size-4 shrink-0 text-muted duration-200 motion-safe:transition-transform"
        :class="{ 'rotate-180': localOpen }"
        aria-hidden="true"
      />
    </UButton>
    <template #content>
      <div :class="cn('min-w-0 border-t border-hairline p-4', props.contentClass)">
        <slot />
      </div>
    </template>
  </UCollapsible>
</template>
