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
    class?: HTMLAttributes['class']
    bodyClass?: HTMLAttributes['class']
    closeLabel?: string
  }>(),
  { open: false, closeLabel: 'Schließen' },
)
const emit = defineEmits<{
  'update:open': [value: boolean]
  openAutoFocus: [event: Event]
}>()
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
            'fixed top-1/2 left-1/2 z-50 flex max-h-[min(90dvh,48rem)] w-[min(32rem,calc(100%-2rem))] -translate-x-1/2 -translate-y-1/2 flex-col rounded-2xl border border-t-[3px] border-hairline border-t-primary/70 bg-elevated text-foreground shadow-xl ring-1 ring-hairline/60 focus:outline-none',
            props.class,
          )
        "
        @open-auto-focus="emit('openAutoFocus', $event)"
      >
        <div
          class="flex shrink-0 items-start justify-between gap-4 rounded-t-2xl border-b border-hairline surface-hero tone-blue px-5 py-4"
        >
          <div class="min-w-0 pt-1">
            <DialogTitle class="font-display text-lg font-semibold tracking-tight wrap-anywhere">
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
              class="size-10 shrink-0"
            >
              <X class="size-5" aria-hidden="true" />
            </Button>
          </DialogClose>
        </div>
        <div :class="cn('min-h-0 flex-1 overflow-y-auto overscroll-contain p-5', props.bodyClass)">
          <slot />
        </div>
        <div
          v-if="$slots.footer"
          class="shrink-0 rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4"
        >
          <slot name="footer" />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
