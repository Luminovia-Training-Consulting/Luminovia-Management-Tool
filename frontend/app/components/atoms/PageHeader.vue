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
    class?: HTMLAttributes['class']
  }>(),
  { accent: 'blue' },
)
</script>

<template>
  <header
    :class="
      cn(
        'flex min-w-0 flex-col items-start justify-between gap-4 rounded-3xl border surface-hero px-5 py-5 shadow-xs sm:flex-row sm:flex-wrap sm:items-center sm:px-7 sm:py-6',
        toneClass[props.accent],
        props.class,
      )
    "
  >
    <div class="min-w-0 flex-1 space-y-1.5">
      <p v-if="eyebrow" class="text-xs font-semibold tracking-[0.14em] text-tone uppercase">
        {{ eyebrow }}
      </p>
      <h1
        v-if="level === 1"
        class="font-display text-3xl leading-tight font-semibold tracking-tight wrap-anywhere sm:text-4xl"
      >
        {{ title }}
      </h1>
      <h2
        v-else
        class="font-display text-2xl leading-tight font-semibold tracking-tight wrap-anywhere sm:text-3xl"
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
