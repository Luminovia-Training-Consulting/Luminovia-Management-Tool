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
  <div :class="cn('w-full min-w-0 overflow-x-auto rounded-xl border border-hairline bg-card', props.class)">
    <table :class="cn('w-full border-collapse text-left text-sm', props.tableClass)">
      <caption v-if="props.caption" class="sr-only">
        {{
          props.caption
        }}
      </caption>
      <slot />
    </table>
  </div>
</template>
