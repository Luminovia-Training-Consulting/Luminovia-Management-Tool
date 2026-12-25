<script lang="ts">
export interface MenuActionItem {
  key: string
  label: string
  icon?: string
  disabled?: boolean
  destructive?: boolean
  separatorBefore?: boolean
}
</script>

<script setup lang="ts">
import type { DropdownMenuItem } from '#ui/types'
import { computed } from 'vue'

const props = withDefaults(
  defineProps<{
    count: number
    total?: number
    label?: string
    busy?: boolean
    alwaysShow?: boolean
    items?: readonly MenuActionItem[]
    actionsLabel?: string
  }>(),
  {
    busy: false,
    alwaysShow: false,
    items: () => [],
    actionsLabel: 'Aktionen',
  },
)

const emit = defineEmits<{
  selectAll: []
  clear: []
  action: [key: string]
}>()

const visible = computed(() => props.alwaysShow || props.count > 0)
const summaryLabel = computed(() => {
  if (props.label) return props.label
  if (props.total !== undefined) return `${props.count} von ${props.total} ausgewählt`
  return `${props.count} ausgewählt`
})
const showSelectAll = computed(() => props.total === undefined || props.count < props.total)

const dropdownItems = computed<DropdownMenuItem[][]>(() => {
  const groups: DropdownMenuItem[][] = []
  let current: DropdownMenuItem[] = []
  for (const item of props.items) {
    if (item.separatorBefore && current.length) {
      groups.push(current)
      current = []
    }
    const entry: DropdownMenuItem = {
      label: item.label,
      disabled: item.disabled,
      ...(item.destructive ? { color: 'error' as const } : {}),
      ...(item.icon ? { icon: item.icon } : {}),
      onSelect: () => emit('action', item.key),
    }
    current.push(entry)
  }
  if (current.length) groups.push(current)
  return groups
})
const compactIdle = computed(() => props.count === 0 && !props.items.length)
</script>

<template>
  <div
    v-if="visible"
    role="region"
    :aria-label="summaryLabel"
    class="portal-bulk-bar fixed inset-x-2 bottom-[calc(4rem+env(safe-area-inset-bottom))] z-40 rounded-2xl border border-hairline bg-elevated/95 px-3 pt-2 pb-[max(0.5rem,env(safe-area-inset-bottom))] shadow-lg ring-1 ring-hairline/60 backdrop-blur-md print:hidden sm:inset-x-4 lg:inset-x-auto lg:end-6 lg:bottom-4 lg:max-w-[min(78rem,calc(100vw-19.5rem))] lg:p-3"
  >
    <div
      :class="
        compactIdle
          ? 'flex items-center justify-between gap-2 lg:gap-3'
          : 'flex flex-col gap-1.5 lg:flex-row lg:items-center lg:justify-between lg:gap-3'
      "
    >
      <div class="flex min-w-0 items-center gap-2 lg:flex-wrap">
        <UBadge color="primary" variant="subtle" class="shrink-0 tabular-nums">{{ props.count }}</UBadge>
        <span
          :class="[
            'truncate text-xs font-medium text-foreground tabular-nums sm:text-sm',
            $slots.default ? 'max-w-[55%] shrink-0 lg:max-w-none' : 'min-w-0',
          ]"
        >
          {{ summaryLabel }}
        </span>
        <div
          v-if="$slots.default"
          class="flex min-w-0 flex-1 items-center gap-1.5 overflow-x-auto overscroll-x-contain [scrollbar-width:none] *:shrink-0 *:whitespace-nowrap lg:flex-initial lg:flex-wrap lg:overflow-visible [&::-webkit-scrollbar]:hidden"
        >
          <slot />
        </div>
      </div>
      <div
        :class="
          compactIdle
            ? 'flex shrink-0 items-center gap-1.5'
            : '-mx-1 -my-1 flex min-w-0 items-center gap-1.5 overflow-x-auto overscroll-x-contain px-1 py-1 [scrollbar-width:none] *:shrink-0 [&_button]:whitespace-nowrap lg:m-0 lg:flex-wrap lg:justify-end lg:overflow-visible lg:p-0 [&::-webkit-scrollbar]:hidden'
        "
      >
        <UButton
          v-if="showSelectAll"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="shrink-0 rounded-full whitespace-nowrap"
          :disabled="props.busy || props.total === 0"
          @click="emit('selectAll')"
        >
          Alle auswählen
        </UButton>
        <UButton
          v-if="props.count > 0"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="shrink-0 rounded-full whitespace-nowrap"
          :disabled="props.busy"
          @click="emit('clear')"
        >
          Auswahl aufheben
        </UButton>
        <slot name="actions" />
        <UDropdownMenu
          v-if="props.items.length"
          :items="dropdownItems"
          :content="{ align: 'end', side: 'top', sideOffset: 6 }"
        >
          <UButton
            type="button"
            color="primary"
            variant="solid"
            size="sm"
            class="shrink-0 rounded-full whitespace-nowrap"
            trailing-icon="i-lucide-chevron-down"
            :disabled="props.busy || props.count === 0"
            :aria-busy="props.busy || undefined"
          >
            {{ props.actionsLabel }}
          </UButton>
          <template #item-leading="{ item }">
            <UIcon
              v-if="item.icon"
              :name="item.icon"
              class="size-4 shrink-0"
              :class="item.color === 'error' ? 'text-danger' : 'text-muted'"
              aria-hidden="true"
            />
          </template>
        </UDropdownMenu>
      </div>
    </div>
  </div>
</template>
