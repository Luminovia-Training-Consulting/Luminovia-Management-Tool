<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ class?: HTMLAttributes['class'] }>()
</script>
<template>
  <div
    :class="
      cn(
        'rounded-xl border border-hairline/90 bg-card p-5 text-card-foreground shadow-xs transition-colors duration-150',
        props.class,
      )
    "
  >
    <slot />
  </div>
</template>
