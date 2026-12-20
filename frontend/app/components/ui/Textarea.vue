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
        'min-h-24 w-full min-w-0 resize-y rounded-md border border-input bg-card p-3 text-base placeholder:text-muted-foreground disabled:opacity-50 md:text-sm',
        props.class,
      )
    "
  />
</template>
