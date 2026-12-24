<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    title: string
    eyebrow?: string
    description?: string
    level?: 1 | 2
    /** Tone of the hero wash (defaults to the primary blue). */
    accent?: Tone
    /** Tighter vertical spacing for nested/secondary sections. */
    compact?: boolean
    class?: HTMLAttributes['class']
  }>(),
  { accent: 'blue', compact: false },
)
</script>

<template>
  <header
    :class="
      cn(
        'flex min-w-0 flex-col items-start justify-between gap-4 border surface-hero shadow-xs sm:flex-row sm:flex-wrap sm:items-center',
        props.compact ? 'rounded-2xl px-4 py-3.5 sm:px-5 sm:py-4' : 'rounded-3xl px-5 py-5 sm:px-7 sm:py-6',
        toneClass[props.accent],
        props.class,
      )
    "
  >
    <div class="min-w-0 flex-1 space-y-1.5 sm:min-w-60 sm:basis-64">
      <p v-if="eyebrow" class="text-xs font-semibold tracking-[0.14em] text-tone uppercase">
        {{ eyebrow }}
      </p>
      <h1
        v-if="level === 1"
        :class="
          cn(
            'font-display leading-tight font-semibold tracking-tight wrap-anywhere',
            props.compact ? 'text-2xl sm:text-3xl' : 'text-3xl sm:text-4xl',
          )
        "
      >
        {{ title }}
      </h1>
      <h2
        v-else
        :class="
          cn(
            'font-display leading-tight font-semibold tracking-tight wrap-anywhere',
            props.compact ? 'text-xl sm:text-2xl' : 'text-2xl sm:text-3xl',
          )
        "
      >
        {{ title }}
      </h2>
      <p v-if="description" class="max-w-prose text-sm text-muted-foreground wrap-anywhere sm:text-base">
        {{ description }}
      </p>
    </div>
    <div v-if="$slots.actions" class="flex max-w-full min-w-0 flex-wrap items-center gap-2">
      <slot name="actions" />
    </div>
  </header>
</template>
