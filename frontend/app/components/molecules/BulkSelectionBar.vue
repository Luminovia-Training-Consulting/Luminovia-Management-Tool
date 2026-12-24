<script lang="ts">
import type { Component } from 'vue'

export interface MenuActionItem {
  key: string
  label: string
  icon?: string | Component
  disabled?: boolean
  destructive?: boolean
  separatorBefore?: boolean
}
</script>

<script setup lang="ts">
import type { DropdownMenuItem } from '#ui/types'
import { computed } from 'vue'

interface MappedDropdownItem extends DropdownMenuItem {
  legacyIcon?: Component
}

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

const dropdownItems = computed<MappedDropdownItem[][]>(() => {
  const groups: MappedDropdownItem[][] = []
  let current: MappedDropdownItem[] = []
  for (const item of props.items) {
    if (item.separatorBefore && current.length) {
      groups.push(current)
      current = []
    }
    const entry: MappedDropdownItem = {
      label: item.label,
      disabled: item.disabled,
      ...(item.destructive ? { color: 'error' as const } : {}),
      ...(typeof item.icon === 'string' ? { icon: item.icon } : item.icon ? { legacyIcon: item.icon } : {}),
      onSelect: () => emit('action', item.key),
    }
    current.push(entry)
  }
  if (current.length) groups.push(current)
  return groups
})
</script>

<template>
  <div
    v-if="visible"
    role="region"
    :aria-label="summaryLabel"
    class="sticky bottom-[calc(4.25rem+env(safe-area-inset-bottom))] z-40 rounded-2xl border border-hairline bg-elevated/95 p-3 shadow-lg ring-1 ring-hairline/60 backdrop-blur-md lg:bottom-4"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 flex-wrap items-center gap-2">
        <UBadge color="primary" variant="subtle" class="tabular-nums">{{ props.count }}</UBadge>
        <span class="text-sm font-medium text-foreground tabular-nums">{{ summaryLabel }}</span>
        <slot />
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="showSelectAll"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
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
          class="rounded-full"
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
            class="rounded-full"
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
              :class="item.color === 'error' ? 'text-danger' : 'text-muted-foreground'"
              aria-hidden="true"
            />
            <component
              :is="item.legacyIcon"
              v-else-if="item.legacyIcon"
              class="size-4 shrink-0"
              :class="item.color === 'error' ? 'text-danger' : 'text-muted-foreground'"
              aria-hidden="true"
            />
          </template>
        </UDropdownMenu>
      </div>
    </div>
  </div>
</template>
