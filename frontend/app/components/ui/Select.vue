<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ class?: HTMLAttributes['class'] }>()
const model = defineModel<string>()
</script>
<template>
  <select
    v-model="model"
    :class="
      cn(
        'min-h-11 w-full rounded-md border border-input bg-card px-3 text-base disabled:opacity-50 md:text-sm',
        props.class,
      )
    "
  >
    <slot />
  </select>
</template>
