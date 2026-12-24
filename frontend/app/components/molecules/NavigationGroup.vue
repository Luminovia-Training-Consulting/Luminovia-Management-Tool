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
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{ group: NavigationGroupData; collapsed?: boolean; tone?: Tone; grid?: boolean }>(),
  { tone: 'blue', grid: false },
)
const emit = defineEmits<{ follow: [to: string] }>()

function follow(event: MouseEvent, to: string) {
  if (!event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && event.button === 0)
    emit('follow', to)
}
</script>

<template>
  <section
    :aria-label="group.label"
    :class="
      cn(toneClass[props.tone], collapsed && 'not-first:border-t not-first:border-hairline/60 not-first:pt-3')
    "
  >
    <h2
      :class="
        cn(
          'mb-2 flex items-center gap-2 px-3 font-sans text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase',
          collapsed && 'sr-only',
        )
      "
    >
      <span aria-hidden="true" class="size-1.5 shrink-0 rounded-full bg-tone" />
      {{ group.label }}
    </h2>
    <ul :class="props.grid && !collapsed ? 'grid grid-cols-1 gap-1.5 sm:grid-cols-2' : 'space-y-1'">
      <li v-for="item in group.items" :key="item.to">
        <Button
          as-child
          variant="ghost"
          :class="
            cn(
              'relative min-h-11 w-full justify-start gap-3 rounded-xl px-3 text-sm font-medium text-foreground/80 hover:bg-surface-muted hover:text-foreground lg:min-h-10 [&_svg]:size-4.5',
              props.grid && !collapsed && 'gap-2 px-2.5 py-2 text-xs sm:text-sm',
              item.active &&
                'bg-linear-110 from-brand to-brand-deep font-semibold text-white shadow-md shadow-brand/25 hover:bg-transparent hover:text-white hover:brightness-110',
              collapsed && 'justify-center px-0',
            )
          "
        >
          <RouterLink
            :to="item.to"
            :aria-current="item.active ? 'page' : undefined"
            :title="collapsed ? item.label : undefined"
            @click="follow($event, item.to)"
          >
            <span
              aria-hidden="true"
              :class="
                cn(
                  'grid size-7 shrink-0 place-items-center rounded-lg bg-tone/15 text-tone transition-colors duration-150',
                  item.active && 'bg-white/20 text-white',
                )
              "
            >
              <component :is="item.icon ?? Circle" class="shrink-0" />
            </span>
            <span :class="collapsed ? 'sr-only' : 'min-w-0 text-start wrap-anywhere'">{{ item.label }}</span>
            <Badge
              v-if="item.badge !== undefined"
              :variant="item.active ? 'secondary' : 'tone'"
              :class="collapsed ? 'sr-only' : 'ml-auto tabular-nums'"
            >
              {{ item.badge }}
            </Badge>
          </RouterLink>
        </Button>
      </li>
    </ul>
  </section>
</template>
