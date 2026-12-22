<script setup lang="ts">
import type { Component, HTMLAttributes } from 'vue'
import type { RouteLocationRaw } from 'vue-router'
import { ArrowUpRight } from 'lucide-vue-next'
import { cva, type VariantProps } from 'class-variance-authority'
import { cn } from '~/lib/utils'
import Button from '~/components/ui/Button.vue'
const tones = cva('inline-grid size-8 sm:size-10 shrink-0 place-items-center rounded-lg', {
  variants: {
    tone: {
      primary: 'bg-primary/10 text-primary',
      success: 'bg-success/10 text-success',
      calendar: 'bg-calendar/10 text-calendar',
    },
  },
  defaultVariants: { tone: 'primary' },
})
const props = defineProps<{
  icon: Component
  label: string
  shortLabel?: string
  value: string | number
  to: RouteLocationRaw
  tone?: VariantProps<typeof tones>['tone']
  class?: HTMLAttributes['class']
}>()
</script>
<template>
  <Button
    variant="outline"
    as-child
    :class="
      cn(
        'group h-full w-full min-w-0 flex-col items-start justify-start gap-2 rounded-xl border-hairline bg-card p-3 text-left shadow-xs transition-all duration-150 hover:-translate-y-0.5 hover:border-primary/40 hover:shadow-sm motion-reduce:hover:translate-y-0 sm:gap-3 sm:p-4 xl:flex-row xl:items-center',
        props.class,
      )
    "
  >
    <NuxtLink :to="to" :aria-label="label + ' · ' + value">
      <span :class="tones({ tone })"><component :is="icon" class="size-5!" aria-hidden="true" /></span>
      <span class="grid min-w-0 flex-1 gap-1">
        <strong
          class="font-mono text-xl leading-none sm:text-2xl font-semibold tracking-tight tabular-nums wrap-anywhere"
          >{{ value }}</strong
        >
        <span class="text-xs font-normal text-muted-foreground wrap-anywhere sm:text-sm">
          <span v-if="shortLabel" class="sm:hidden">{{ shortLabel }}</span>
          <span :class="shortLabel && 'max-sm:sr-only'">{{ label }}</span>
        </span>
      </span>
      <ArrowUpRight
        aria-hidden="true"
        class="hidden shrink-0 text-muted-foreground transition-transform duration-150 group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-primary xl:block"
      />
    </NuxtLink>
  </Button>
</template>
