<script setup lang="ts">
import { computed } from 'vue'
import { ChevronDown } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'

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
        <Badge variant="default" class="tabular-nums">{{ props.count }}</Badge>
        <span class="text-sm font-medium text-foreground tabular-nums">{{ summaryLabel }}</span>
        <slot />
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-if="showSelectAll"
          type="button"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="props.busy || props.total === 0"
          @click="emit('selectAll')"
        >
          Alle auswählen
        </Button>
        <Button
          v-if="props.count > 0"
          type="button"
          variant="ghost"
          size="sm"
          shape="pill"
          :disabled="props.busy"
          @click="emit('clear')"
        >
          Auswahl aufheben
        </Button>
        <slot name="actions" />
        <DropdownMenu
          v-if="props.items.length"
          :items="props.items"
          align="end"
          side="top"
          @select="emit('action', $event)"
        >
          <template #trigger>
            <Button
              type="button"
              variant="default"
              size="sm"
              shape="pill"
              :disabled="props.busy || props.count === 0"
              :aria-busy="props.busy || undefined"
            >
              <span>{{ props.actionsLabel }}</span>
              <ChevronDown aria-hidden="true" />
            </Button>
          </template>
        </DropdownMenu>
      </div>
    </div>
  </div>
</template>
