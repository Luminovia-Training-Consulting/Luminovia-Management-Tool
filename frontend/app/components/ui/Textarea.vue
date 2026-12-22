<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ class?: HTMLAttributes['class'] }>()
const model = defineModel<string>()
</script>
<template>
  <textarea
    v-model="model"
    :class="
      cn(
        'min-h-24 w-full min-w-0 resize-y rounded-lg border border-input bg-card p-3 text-base shadow-2xs placeholder:text-muted-foreground transition-colors duration-150 hover:border-foreground/30 focus-visible:border-ring focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/20 aria-invalid:border-danger aria-invalid:focus-visible:ring-danger/30 disabled:opacity-50 md:text-sm',
        props.class,
      )
    "
  />
</template>
