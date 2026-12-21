<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ class?: HTMLAttributes['class'] }>()
</script>
<template>
  <div
    :class="
      cn(
        'rounded-xl border border-hairline bg-card p-5 text-card-foreground shadow-sm transition-colors duration-150',
        props.class,
      )
    "
  >
    <slot />
  </div>
</template>
