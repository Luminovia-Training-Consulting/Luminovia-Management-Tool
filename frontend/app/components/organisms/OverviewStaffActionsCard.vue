<script setup lang="ts">
import type { OverviewStaffAction } from '~/composables/overview/useOverviewStaffActions'
import { portalCardClass, toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'

defineProps<{
  actions: readonly OverviewStaffAction[]
}>()
</script>

<template>
  <section aria-label="Verwaltung und Steuerung" class="min-w-0">
    <UCard
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid min-w-0 gap-3.5 p-4 sm:gap-4 sm:p-5' }"
    >
      <h3 class="font-display text-lg font-semibold tracking-tight">Steuerung &amp; Verwaltung</h3>
      <div class="grid min-w-0 grid-cols-2 gap-2.5 sm:gap-3 lg:grid-cols-3">
        <NuxtLink
          v-for="(item, index) in actions"
          :key="item.to"
          :to="item.to"
          :class="
            cn(
              'group flex min-w-0 items-center justify-between gap-2 rounded-2xl border border-hairline/90 border-t-[3px] border-t-tone bg-surface-muted/40 px-3 py-3 text-left shadow-2xs transition-all duration-150 hover:-translate-y-0.5 hover:border-tone/50 hover:bg-tone/10 hover:shadow-sm motion-reduce:hover:translate-y-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary max-lg:last:odd:col-span-2 sm:items-start sm:gap-3 sm:p-3.5',
              toneClass[toneAt(index)],
            )
          "
        >
          <span
            class="hidden size-9 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone transition-transform duration-150 group-hover:scale-105 sm:grid"
          >
            <UIcon :name="item.icon" class="size-4" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <span class="flex min-w-0 items-center justify-between gap-1.5 sm:gap-2">
              <span class="min-w-0 text-xs leading-snug font-semibold wrap-break-word sm:text-sm">
                <span v-if="item.shortLabel" aria-hidden="true" class="sm:hidden">{{ item.shortLabel }}</span>
                <span :class="item.shortLabel && 'max-sm:sr-only'">{{ item.label }}</span>
              </span>
              <UIcon
                name="i-lucide-arrow-right"
                class="size-3.5 shrink-0 text-muted transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-tone sm:size-4"
                aria-hidden="true"
              />
            </span>
            <span class="hidden text-xs text-muted wrap-anywhere sm:block">{{ item.description }}</span>
          </span>
        </NuxtLink>
      </div>
    </UCard>
  </section>
</template>
