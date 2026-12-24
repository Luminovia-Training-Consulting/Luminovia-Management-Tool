<script setup lang="ts">
import type { Dashboard } from '~/lib/dashboard'
import { portalCardClass } from '~/lib/tones'
defineProps<{ counts: NonNullable<Dashboard['management']>; company: boolean }>()
const statTones = ['tone-peach', 'tone-yellow', 'tone-pink'] as const
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'pink' })">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <UIcon name="i-lucide-list-checks" class="size-5" aria-hidden="true" />
        </span>
        <h2 class="font-display text-lg font-semibold tracking-tight">Im Blick behalten</h2>
      </div>
      <UButton
        :to="company ? '/courses' : '/job-board'"
        color="primary"
        variant="soft"
        size="sm"
        trailing-icon="i-lucide-arrow-right"
        class="rounded-full"
      >
        {{ company ? 'Kurse verwalten' : 'Aufträge verwalten' }}
      </UButton>
    </div>
    <ul class="mt-4 grid gap-3 text-sm sm:grid-cols-3">
      <li
        v-for="(row, index) in [
          { label: 'Entwürfe', count: counts.drafts, to: company ? '/courses' : '/job-board' },
          { label: 'Nächste 14 Tage', count: counts.upcoming, to: '/calendar' },
          {
            label: company ? 'Beginn verstrichen' : 'Frist abgelaufen',
            count: counts.expired,
            to: company ? '/courses' : '/job-board',
          },
        ]"
        :key="row.label"
        :class="statTones[index]"
        class="rounded-xl border border-tone/25 surface-tone transition-colors hover:border-tone/50"
      >
        <NuxtLink
          :to="row.to"
          class="flex items-center justify-between gap-2 rounded-xl px-4 py-3 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <span class="font-medium text-muted-foreground">{{ row.label }}</span>
          <span class="font-display text-xl font-bold text-tone tabular-nums">{{ row.count }}</span>
        </NuxtLink>
      </li>
    </ul>
  </UCard>
</template>
