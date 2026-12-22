<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

const props = defineProps<{
  title: string
  eyebrow?: string
  description?: string
  level?: 1 | 2
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <header
    :class="
      cn(
        'flex min-w-0 flex-wrap items-start justify-between gap-3 rounded-xl border border-hairline bg-card p-5 shadow-2xs',
        props.class,
      )
    "
  >
    <div class="min-w-0 flex-1 space-y-1">
      <p v-if="eyebrow" class="text-xs font-medium tracking-wider text-muted-foreground uppercase">
        {{ eyebrow }}
      </p>
      <h1 v-if="level === 1" class="text-2xl font-semibold tracking-tight wrap-anywhere">
        {{ title }}
      </h1>
      <h2 v-else class="text-xl font-semibold tracking-tight wrap-anywhere">
        {{ title }}
      </h2>
      <p v-if="description" class="text-sm text-muted-foreground wrap-anywhere">
        {{ description }}
      </p>
    </div>
    <div v-if="$slots.actions" class="flex max-w-full min-w-0 flex-wrap items-center gap-2">
      <slot name="actions" />
    </div>
  </header>
</template>
