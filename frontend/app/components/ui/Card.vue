<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    class?: HTMLAttributes['class']
    /** Coloured top border in the given palette tone; also sets `--tone` for children (`text-tone`). */
    accent?: Tone | 'none'
    /** Surface treatment: plain card, diagonal hero wash, flat tint, or rich KPI tile wash. */
    surface?: 'default' | 'hero' | 'tinted' | 'tile'
    /** Hover lift for clickable cards (links, navigation tiles). */
    interactive?: boolean
    /** Semantic container element. */
    as?: 'div' | 'section' | 'article' | 'li' | 'aside'
  }>(),
  { accent: 'none', surface: 'default', interactive: false, as: 'div' },
)

const surfaces = {
  default: 'bg-card',
  hero: 'surface-hero',
  tinted: 'surface-tone',
  tile: 'surface-tile',
} as const
</script>
<template>
  <component
    :is="props.as"
    :class="
      cn(
        'min-w-0 rounded-2xl border border-hairline/90 p-5 text-card-foreground shadow-xs transition-[color,background-color,border-color,box-shadow,translate] duration-150',
        surfaces[props.surface],
        props.accent !== 'none' && [toneClass[props.accent], 'border-t-[3px] border-t-tone'],
        props.interactive &&
          'hover:-translate-y-0.5 hover:border-tone/50 hover:shadow-md focus-within:border-tone/60 motion-reduce:hover:translate-y-0',
        props.class,
      )
    "
  >
    <slot />
  </component>
</template>
