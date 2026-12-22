<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

const props = defineProps<{
  caption?: string
  class?: HTMLAttributes['class']
  tableClass?: HTMLAttributes['class']
}>()
</script>

<template>
  <div
    :class="
      cn('w-full min-w-0 overflow-x-auto rounded-xl border border-hairline bg-card shadow-2xs', props.class)
    "
  >
    <table
      :class="
        cn(
          'w-full border-collapse text-left text-sm [&_thead]:bg-surface-muted/50 [&_tbody_tr]:transition-colors [&_tbody_tr:hover]:bg-surface-muted/40',
          props.tableClass,
        )
      "
    >
      <caption v-if="props.caption" class="sr-only">
        {{
          props.caption
        }}
      </caption>
      <slot />
    </table>
  </div>
</template>
