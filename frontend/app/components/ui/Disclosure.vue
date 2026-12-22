<script setup lang="ts">
import { CollapsibleRoot, CollapsibleTrigger, CollapsibleContent } from 'reka-ui'
import { ChevronDown } from 'lucide-vue-next'
import { ref, watch, type HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
import Button from './Button.vue'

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
  <CollapsibleRoot
    :open="localOpen"
    :disabled="props.disabled"
    :class="
      cn(
        'min-w-0 rounded-xl border border-hairline bg-card shadow-2xs transition-colors hover:border-input/80',
        props.class,
      )
    "
    @update:open="onUpdateOpen"
  >
    <CollapsibleTrigger as-child>
      <Button
        variant="ghost"
        :class="cn('h-auto w-full justify-start gap-3 rounded-xl px-4 py-3.5 text-left', props.triggerClass)"
      >
        <slot name="icon" />
        <span class="min-w-0 flex-1 wrap-anywhere"
          ><slot name="summary">{{ props.label }}</slot></span
        >
        <ChevronDown
          class="shrink-0 text-muted-foreground motion-safe:transition-transform duration-200"
          :class="{ 'rotate-180': localOpen }"
          aria-hidden="true"
        />
      </Button>
    </CollapsibleTrigger>
    <CollapsibleContent :class="cn('min-w-0 border-t border-hairline p-4', props.contentClass)"
      ><slot
    /></CollapsibleContent>
  </CollapsibleRoot>
</template>
