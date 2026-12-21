<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import Label from '~/components/ui/Label.vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ label: string; hint?: string; class?: HTMLAttributes['class'] }>()
</script>
<template>
  <Label :class="cn('grid min-w-0 content-start gap-1.5 text-sm font-medium leading-normal', props.class)">
    <span>{{ label }}</span>
    <slot />
    <span v-if="hint" class="text-xs font-normal text-muted-foreground">{{ hint }}</span>
  </Label>
</template>
