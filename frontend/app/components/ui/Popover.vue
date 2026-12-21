<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    open?: boolean
    align?: 'start' | 'center' | 'end'
    side?: 'top' | 'right' | 'bottom' | 'left'
    sideOffset?: number
    class?: HTMLAttributes['class']
  }>(),
  { open: undefined, align: 'center', side: 'bottom', sideOffset: 6 },
)
const emit = defineEmits<{ 'update:open': [value: boolean] }>()
</script>

<template>
  <PopoverRoot :open="props.open" @update:open="emit('update:open', $event)">
    <PopoverTrigger as-child>
      <slot name="trigger" />
    </PopoverTrigger>
    <PopoverPortal>
      <PopoverContent
        :align="props.align"
        :side="props.side"
        :side-offset="props.sideOffset"
        :class="
          cn(
            'z-50 w-72 max-w-[calc(100vw-2rem)] rounded-xl border border-hairline bg-elevated p-4 text-sm text-foreground shadow-lg focus:outline-none',
            props.class,
          )
        "
      >
        <slot />
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>
