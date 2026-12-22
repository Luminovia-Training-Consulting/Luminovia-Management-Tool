<script setup lang="ts">
import type { Component, HTMLAttributes } from 'vue'
import {
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuPortal,
  DropdownMenuRoot,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from 'reka-ui'
import { cn } from '~/lib/utils'

export interface MenuActionItem {
  key: string
  label: string
  icon?: Component
  disabled?: boolean
  destructive?: boolean
  separatorBefore?: boolean
}

const props = withDefaults(
  defineProps<{
    items?: readonly MenuActionItem[]
    label?: string
    align?: 'start' | 'center' | 'end'
    side?: 'top' | 'right' | 'bottom' | 'left'
    sideOffset?: number
    class?: HTMLAttributes['class']
  }>(),
  { align: 'end', side: 'bottom', sideOffset: 6 },
)
const emit = defineEmits<{ select: [key: string] }>()
</script>

<template>
  <DropdownMenuRoot>
    <DropdownMenuTrigger as-child>
      <slot name="trigger" />
    </DropdownMenuTrigger>
    <DropdownMenuPortal>
      <DropdownMenuContent
        :align="props.align"
        :side="props.side"
        :side-offset="props.sideOffset"
        :class="
          cn(
            'z-50 min-w-44 rounded-xl border border-hairline bg-elevated p-1.5 text-sm text-foreground shadow-lg ring-1 ring-hairline/60 focus:outline-none',
            props.class,
          )
        "
      >
        <DropdownMenuLabel
          v-if="props.label"
          class="px-2.5 py-1.5 text-xs font-semibold text-muted-foreground"
        >
          {{ props.label }}
        </DropdownMenuLabel>
        <slot>
          <template v-for="item in props.items" :key="item.key">
            <DropdownMenuSeparator v-if="item.separatorBefore" class="my-1 h-px bg-hairline" />
            <DropdownMenuItem
              :disabled="item.disabled"
              :class="
                cn(
                  'flex min-h-9 cursor-pointer items-center gap-2 rounded-md px-2.5 py-1.5 text-sm outline-none select-none',
                  'focus:bg-accent focus:text-accent-foreground data-[disabled]:pointer-events-none data-[disabled]:opacity-50',
                  item.destructive && 'text-danger focus:bg-danger/10 focus:text-danger',
                )
              "
              @select="emit('select', item.key)"
            >
              <component :is="item.icon" v-if="item.icon" class="size-4 shrink-0" aria-hidden="true" />
              <span class="min-w-0 flex-1 truncate">{{ item.label }}</span>
            </DropdownMenuItem>
          </template>
        </slot>
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
</template>
