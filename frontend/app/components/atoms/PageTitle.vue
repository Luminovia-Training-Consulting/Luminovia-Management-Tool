<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    title: string
    level?: 1 | 2
    size?: 'lg' | 'xl' | '2xl'
    /** Render as the gradient hero title card instead of a plain heading. */
    hero?: boolean
    /** Tone of the hero wash. */
    accent?: Tone
    class?: HTMLAttributes['class']
  }>(),
  {
    level: 2,
    hero: false,
    accent: 'blue',
  },
)

const sizeClass = {
  lg: 'text-lg font-semibold',
  xl: 'text-xl font-semibold',
  '2xl': 'text-2xl font-semibold',
}
</script>

<template>
  <div
    v-if="hero"
    :class="
      cn(
        'min-w-0 rounded-3xl border surface-hero px-5 py-5 shadow-xs sm:px-7 sm:py-6',
        toneClass[props.accent],
        props.class,
      )
    "
  >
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
  </div>
  <h1
    v-else-if="level === 1"
    :class="cn('font-display tracking-tight', sizeClass[size ?? '2xl'], props.class)"
  >
    {{ title }}
  </h1>
  <h2 v-else :class="cn('font-display tracking-tight', sizeClass[size ?? 'xl'], props.class)">{{ title }}</h2>
</template>
