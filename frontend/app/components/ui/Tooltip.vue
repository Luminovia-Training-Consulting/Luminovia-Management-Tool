<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { TooltipContent, TooltipPortal, TooltipProvider, TooltipRoot, TooltipTrigger } from 'reka-ui'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    text?: string
    side?: 'top' | 'right' | 'bottom' | 'left'
    sideOffset?: number
    delayDuration?: number
    disabled?: boolean
    class?: HTMLAttributes['class']
  }>(),
  { side: 'top', sideOffset: 6, delayDuration: 300, disabled: false },
)
</script>

<template>
  <TooltipProvider :delay-duration="props.delayDuration">
    <TooltipRoot :disabled="props.disabled">
      <TooltipTrigger as-child>
        <slot />
      </TooltipTrigger>
      <TooltipPortal>
        <TooltipContent
          :side="props.side"
          :side-offset="props.sideOffset"
          :class="
            cn(
              'z-[65] max-w-xs rounded-md border border-hairline bg-elevated px-2.5 py-1.5 text-xs text-foreground shadow-md',
              props.class,
            )
          "
        >
          <slot name="content">{{ props.text }}</slot>
        </TooltipContent>
      </TooltipPortal>
    </TooltipRoot>
  </TooltipProvider>
</template>
