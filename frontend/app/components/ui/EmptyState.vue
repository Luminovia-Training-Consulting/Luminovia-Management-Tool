<script setup lang="ts">
import type { Component, HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    icon?: Component
    title?: string
    message?: string
    role?: 'status' | 'region'
    class?: HTMLAttributes['class']
  }>(),
  { role: 'status' },
)
</script>

<template>
  <div
    :role="props.role"
    :class="
      cn(
        'flex flex-col items-center justify-center gap-3 rounded-xl border border-hairline bg-surface p-6 text-center text-muted-foreground',
        props.class,
      )
    "
  >
    <slot name="icon">
      <component :is="props.icon" v-if="props.icon" class="size-6 shrink-0" aria-hidden="true" />
    </slot>
    <p v-if="props.title" class="text-sm font-semibold text-foreground">{{ props.title }}</p>
    <p v-if="props.message || $slots.default" class="max-w-md text-sm wrap-anywhere">
      <slot>{{ props.message }}</slot>
    </p>
    <div v-if="$slots.actions" class="flex flex-wrap items-center justify-center gap-2 pt-1">
      <slot name="actions" />
    </div>
  </div>
</template>
