<script setup lang="ts">
import type { Component, HTMLAttributes } from 'vue'
import { computed } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { ArrowUpRight } from 'lucide-vue-next'
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

type MetricTone = Tone | 'primary' | 'success' | 'calendar'
const legacyToneMap: Record<'primary' | 'success' | 'calendar', Tone> = {
  primary: 'blue',
  success: 'mint',
  calendar: 'yellow',
}

const props = withDefaults(
  defineProps<{
    icon: Component
    label: string
    shortLabel?: string
    value: string | number
    to: RouteLocationRaw
    tone?: MetricTone
    wide?: boolean
    class?: HTMLAttributes['class']
  }>(),
  { tone: 'blue', wide: false },
)

const resolvedTone = computed<Tone>(() =>
  props.tone in legacyToneMap
    ? legacyToneMap[props.tone as keyof typeof legacyToneMap]
    : (props.tone as Tone),
)
</script>
<template>
  <NuxtLink
    :to="to"
    :aria-label="label + ' · ' + value"
    :class="
      cn(
        'group flex h-full w-full min-w-0 flex-col items-stretch justify-between gap-3 rounded-2xl border p-4 text-left whitespace-normal shadow-xs transition-all duration-150 hover:-translate-y-0.5 hover:shadow-md hover:brightness-105 active:scale-[0.98] motion-reduce:hover:translate-y-0 motion-reduce:active:scale-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-canvas sm:p-5',
        props.wide && 'max-sm:flex-row max-sm:items-center max-sm:justify-between max-sm:gap-4',
        toneClass[resolvedTone],
        'surface-tile',
        props.class,
      )
    "
  >
    <span class="flex items-start justify-between gap-2">
      <span class="text-sm font-semibold text-foreground wrap-anywhere">
        <span v-if="shortLabel" class="sm:hidden">{{ shortLabel }}</span>
        <span :class="shortLabel && 'max-sm:sr-only'">{{ label }}</span>
      </span>
      <ArrowUpRight
        aria-hidden="true"
        :class="
          cn(
            'size-4 shrink-0 text-tone/80 transition-transform duration-150 group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-tone',
            props.wide && 'max-sm:hidden',
          )
        "
      />
    </span>
    <span class="flex shrink-0 items-end justify-between gap-3 max-sm:items-center">
      <strong
        class="font-display text-3xl leading-none font-bold tracking-tight text-foreground tabular-nums wrap-anywhere sm:text-4xl"
        >{{ value }}</strong
      >
      <span
        aria-hidden="true"
        class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone"
      >
        <component :is="icon" class="size-5!" />
      </span>
    </span>
  </NuxtLink>
</template>
