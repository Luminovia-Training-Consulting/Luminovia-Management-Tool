<script setup lang="ts">
import { CollapsibleRoot, CollapsibleTrigger, CollapsibleContent } from 'reka-ui'
import { ChevronDown } from 'lucide-vue-next'
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
import Button from './Button.vue'
const props = defineProps<{ label: string; disabled?: boolean; class?: HTMLAttributes['class'] }>()
const open = defineModel<boolean>('open', { required: true })
</script>
<template>
  <CollapsibleRoot
    v-model:open="open"
    :disabled="disabled"
    :class="cn('min-w-0 rounded-xl border bg-card', props.class)"
  >
    <CollapsibleTrigger as-child>
      <Button variant="ghost" class="h-auto w-full justify-start gap-3 rounded-xl px-4 py-3.5 text-left">
        <slot name="icon" />
        <span class="min-w-0 flex-1 wrap-anywhere">{{ label }}</span>
        <ChevronDown
          class="shrink-0 text-muted-foreground motion-safe:transition-transform"
          :class="{ 'rotate-180': open }"
          aria-hidden="true"
        />
      </Button>
    </CollapsibleTrigger>
    <CollapsibleContent class="min-w-0 border-t p-4"><slot /></CollapsibleContent>
  </CollapsibleRoot>
</template>
