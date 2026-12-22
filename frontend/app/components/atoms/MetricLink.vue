<script setup lang="ts">
import type { Component, HTMLAttributes } from 'vue'
import { computed } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { ArrowUpRight } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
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
    class?: HTMLAttributes['class']
  }>(),
  { tone: 'blue' },
)

const resolvedTone = computed<Tone>(() =>
  props.tone in legacyToneMap
    ? legacyToneMap[props.tone as keyof typeof legacyToneMap]
    : (props.tone as Tone),
)
</script>
<template>
  <Button
    variant="ghost"
    as-child
    :class="
      cn(
        'group flex h-full w-full min-w-0 flex-col items-stretch justify-between gap-3 rounded-2xl border p-4 text-left whitespace-normal shadow-xs transition-all duration-150 hover:-translate-y-0.5 hover:shadow-md hover:brightness-105 motion-reduce:hover:translate-y-0 sm:p-5',
        toneClass[resolvedTone],
        'surface-tile hover:bg-transparent',
        props.class,
      )
    "
  >
    <NuxtLink :to="to" :aria-label="label + ' · ' + value">
      <span class="flex items-start justify-between gap-2">
        <span class="text-sm font-semibold text-foreground wrap-anywhere">
          <span v-if="shortLabel" class="sm:hidden">{{ shortLabel }}</span>
          <span :class="shortLabel && 'max-sm:sr-only'">{{ label }}</span>
        </span>
        <ArrowUpRight
          aria-hidden="true"
          class="size-4 shrink-0 text-tone/80 transition-transform duration-150 group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-tone"
        />
      </span>
      <span class="flex items-end justify-between gap-3">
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
  </Button>
</template>
