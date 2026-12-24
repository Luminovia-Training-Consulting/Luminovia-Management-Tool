<script setup lang="ts">
import { ArrowRight, ListChecks } from 'lucide-vue-next'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import type { Dashboard } from '~/lib/dashboard'
defineProps<{ counts: NonNullable<Dashboard['management']>; company: boolean }>()
const statTones = ['tone-peach', 'tone-yellow', 'tone-pink'] as const
</script>
<template>
  <Card accent="pink" class="rounded-2xl">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <ListChecks class="size-5" aria-hidden="true" />
        </span>
        <h2 class="font-display text-lg font-semibold tracking-tight">Im Blick behalten</h2>
      </div>
      <Button as-child variant="tinted" shape="pill" size="sm"
        ><NuxtLink :to="company ? '/courses' : '/job-board'"
          >{{ company ? 'Kurse verwalten' : 'Aufträge verwalten' }}
          <ArrowRight aria-hidden="true" /></NuxtLink
      ></Button>
    </div>
    <dl class="mt-4 grid gap-3 text-sm sm:grid-cols-3">
      <div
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
          <dt class="font-medium text-muted-foreground">{{ row.label }}</dt>
          <dd class="font-display text-xl font-bold text-tone tabular-nums">{{ row.count }}</dd>
        </NuxtLink>
      </div>
    </dl>
  </Card>
</template>
