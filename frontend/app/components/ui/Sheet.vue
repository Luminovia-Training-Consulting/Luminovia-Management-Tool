<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { X } from 'lucide-vue-next'
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from 'reka-ui'
import Button from './Button.vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    open?: boolean
    title: string
    description?: string
    side?: 'left' | 'right'
    class?: HTMLAttributes['class']
    closeLabel?: string
  }>(),
  { open: false, side: 'right', closeLabel: 'Schließen' },
)
const emit = defineEmits<{ 'update:open': [value: boolean] }>()
</script>

<template>
  <DialogRoot :open="props.open" @update:open="emit('update:open', $event)">
    <DialogPortal>
      <DialogOverlay
        class="fixed inset-0 z-50 bg-foreground/35 backdrop-blur-xs transition-opacity duration-150"
      />
      <DialogContent
        :class="
          cn(
            'fixed inset-y-0 z-50 flex h-dvh w-[min(26rem,100%)] flex-col border-hairline bg-elevated text-foreground shadow-xl ring-1 ring-hairline/60',
            'pt-[max(1.25rem,env(safe-area-inset-top))] pb-[env(safe-area-inset-bottom)] focus:outline-none',
            props.side === 'left' ? 'left-0 w-[min(21rem,93%)] rounded-r-3xl border-r' : 'right-0 border-l',
            props.class,
          )
        "
      >
        <div
          class="flex shrink-0 items-start justify-between gap-4 border-b border-hairline surface-hero tone-blue px-5 pb-4"
        >
          <div class="min-w-0 pt-1.5">
            <DialogTitle
              class="flex items-center gap-2 font-display text-lg font-semibold tracking-tight wrap-anywhere"
            >
              <slot name="icon" />
              {{ props.title }}
            </DialogTitle>
            <DialogDescription :class="props.description ? 'mt-1 text-sm text-muted-foreground' : 'sr-only'">
              {{ props.description || props.title }}
            </DialogDescription>
          </div>
          <DialogClose as-child>
            <Button
              type="button"
              size="icon"
              variant="ghost"
              shape="pill"
              :aria-label="props.closeLabel"
              class="size-11 shrink-0"
            >
              <X class="size-5" aria-hidden="true" />
            </Button>
          </DialogClose>
        </div>
        <div class="min-h-0 flex-1 overflow-y-auto overscroll-contain p-5">
          <slot />
        </div>
        <div v-if="$slots.footer" class="shrink-0 border-t border-hairline bg-surface-muted/35 p-5">
          <slot name="footer" />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
