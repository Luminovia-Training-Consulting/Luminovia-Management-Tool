<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

export type SectionNavItem = {
  key: string
  label: string
  to: RouteLocationRaw
  icon?: string
  /** Palette tone of the icon chip and the selected state. */
  tone?: Tone
  current?: boolean
  /** Short count or status shown as a trailing chip. */
  count?: string | number
}

const props = defineProps<{
  label: string
  items: readonly SectionNavItem[]
  class?: HTMLAttributes['class']
}>()
</script>
<template>
  <nav
    :aria-label="label"
    :class="
      cn(
        'flex max-w-full min-w-0 flex-wrap items-center gap-2 rounded-2xl border border-hairline/80 bg-surface-muted/50 p-1.5',
        props.class,
      )
    "
  >
    <NuxtLink
      v-for="item in items"
      :key="item.key"
      :to="item.to"
      :aria-current="item.current ? 'page' : undefined"
      :class="
        cn(
          'group inline-flex min-h-11 max-w-full min-w-0 items-center gap-2 rounded-full px-3.5 py-1.5 text-sm font-medium transition-colors duration-150 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none lg:min-h-10',
          toneClass[item.tone ?? 'blue'],
          item.current
            ? 'bg-tone/15 text-foreground shadow-xs ring-1 ring-tone/45 ring-inset'
            : 'text-muted hover:bg-default hover:text-foreground',
        )
      "
    >
      <span
        v-if="item.icon"
        :class="
          cn(
            'grid size-7 shrink-0 place-items-center rounded-full transition-colors',
            item.current ? 'bg-tone/25 text-tone' : 'bg-tone/10 text-tone/80 group-hover:text-tone',
          )
        "
        ><UIcon :name="item.icon" class="size-4" aria-hidden="true"
      /></span>
      <span class="truncate">{{ item.label }}</span>
      <UBadge
        v-if="item.count !== undefined"
        color="neutral"
        variant="soft"
        size="sm"
        class="bg-default px-2 py-0.5 text-xs font-semibold text-muted tabular-nums"
        >{{ item.count }}</UBadge
      >
    </NuxtLink>
    <span v-if="$slots.default" class="ml-auto flex flex-wrap items-center gap-2"><slot /></span>
  </nav>
</template>
