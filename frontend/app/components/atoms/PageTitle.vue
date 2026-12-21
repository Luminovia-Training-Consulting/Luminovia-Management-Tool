<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    title: string
    level?: 1 | 2
    size?: 'lg' | 'xl' | '2xl'
    class?: HTMLAttributes['class']
  }>(),
  {
    level: 2,
  },
)

const sizeClass = {
  lg: 'text-lg font-semibold',
  xl: 'text-xl font-semibold',
  '2xl': 'text-2xl font-semibold',
}
</script>

<template>
  <h1 v-if="level === 1" :class="cn(sizeClass[size ?? '2xl'], props.class)">{{ title }}</h1>
  <h2 v-else :class="cn(sizeClass[size ?? 'xl'], props.class)">{{ title }}</h2>
</template>
