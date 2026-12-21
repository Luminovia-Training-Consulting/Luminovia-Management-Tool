<script setup lang="ts">
import { computed, type HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'
const props = defineProps<{ value: unknown; label: string; class?: HTMLAttributes['class'] }>()
const text = computed(() => JSON.stringify(props.value, null, 2))
</script>
<template>
  <pre
    tabindex="0"
    :aria-label="label"
    :class="
      cn(
        'max-h-80 min-w-0 overflow-auto rounded-md border border-hairline bg-canvas p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap break-all',
        props.class,
      )
    "
    >{{ text }}</pre>
</template>
