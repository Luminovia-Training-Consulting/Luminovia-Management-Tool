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
  <section :aria-label="group.label" :class="collapsed && 'not-first:border-t not-first:pt-3'">
    <h2
      :class="
        cn(
          'mb-2 px-3 text-[0.6875rem] font-semibold tracking-wider text-muted-foreground/80 uppercase',
          collapsed && 'sr-only',
        )
      "
    >
      {{ group.label }}
    </h2>
    <ul class="space-y-1 lg:space-y-0.5">
      <li v-for="item in group.items" :key="item.to">
        <Button
          as-child
          variant="ghost"
          :class="
            cn(
              'relative min-h-11 w-full justify-start gap-3 rounded-lg px-3 text-sm text-muted-foreground lg:min-h-10 [&_svg]:size-4.5',
              item.active &&
                'bg-accent/85 font-semibold text-primary shadow-2xs hover:bg-accent hover:text-primary',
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
            <span
              v-if="item.active"
              aria-hidden="true"
              class="absolute start-0 h-5 w-1 rounded-full bg-primary"
            />
            <component :is="item.icon ?? Circle" class="shrink-0" aria-hidden="true" />
            <span :class="collapsed ? 'sr-only' : 'min-w-0 text-start wrap-anywhere'">{{ item.label }}</span>
            <Badge v-if="item.badge !== undefined" :class="collapsed ? 'sr-only' : 'ml-auto tabular-nums'">
              {{ item.badge }}
            </Badge>
          </RouterLink>
        </Button>
      </li>
    </ul>
  </section>
</template>
