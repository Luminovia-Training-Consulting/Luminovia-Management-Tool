<script lang="ts">
import type { Component } from 'vue'

export interface NavigationItem {
  label: string
  to: string
  icon?: Component
  badge?: string | number
  active?: boolean
}

export interface NavigationGroupData {
  label: string
  items: readonly NavigationItem[]
}
</script>

<script setup lang="ts">
import { Circle } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { cn } from '~/lib/utils'

defineProps<{ group: NavigationGroupData; collapsed?: boolean }>()
const emit = defineEmits<{ navigate: [to: string] }>()

function navigate(event: MouseEvent, to: string) {
  if (!event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && event.button === 0)
    emit('navigate', to)
}
</script>

<template>
  <section v-if="group.items.length" :aria-label="group.label">
    <h2 :class="cn('mb-2 px-3 text-xs font-medium text-muted-foreground', collapsed && 'sr-only')">
      {{ group.label }}
    </h2>
    <ul class="space-y-1">
      <li v-for="item in group.items" :key="item.to">
        <Button
          as-child
          variant="ghost"
          :class="
            cn(
              'min-h-11 w-full justify-start gap-3 rounded-lg px-3 text-sm text-muted-foreground',
              item.active &&
                'bg-primary/10 font-semibold text-primary hover:bg-primary/15 hover:text-primary',
              collapsed && 'justify-center px-0',
            )
          "
        >
          <RouterLink
            :to="item.to"
            :aria-current="item.active ? 'page' : undefined"
            :title="collapsed ? item.label : undefined"
            @click="navigate($event, item.to)"
          >
            <component :is="item.icon ?? Circle" class="size-[1.125rem] shrink-0" aria-hidden="true" />
            <span :class="collapsed ? 'sr-only' : 'truncate'">{{ item.label }}</span>
            <Badge v-if="item.badge !== undefined" :class="collapsed ? 'sr-only' : 'ml-auto tabular-nums'">
              {{ item.badge }}
            </Badge>
          </RouterLink>
        </Button>
      </li>
    </ul>
  </section>
</template>
