<script setup lang="ts">
import { ArrowRight } from 'lucide-vue-next'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import type { Dashboard } from '~/lib/dashboard'
defineProps<{ counts: NonNullable<Dashboard['management']>; company: boolean }>()
</script>
<template>
  <Card>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold">Im Blick behalten</h2>
      <Button as-child variant="link" size="sm"
        ><NuxtLink :to="company ? '/courses' : '/job-board'"
          >{{ company ? 'Kurse verwalten' : 'Aufträge verwalten' }}
          <ArrowRight aria-hidden="true" /></NuxtLink
      ></Button>
    </div>
    <dl class="mt-3 grid gap-3 text-sm sm:grid-cols-3">
      <div
        v-for="row in [
          { label: 'Entwürfe', count: counts.drafts },
          { label: 'Nächste 14 Tage', count: counts.upcoming },
          { label: company ? 'Beginn verstrichen' : 'Frist abgelaufen', count: counts.expired },
        ]"
        :key="row.label"
        class="flex items-center justify-between gap-2 rounded-lg bg-muted px-3 py-2"
      >
        <dt class="text-muted-foreground">{{ row.label }}</dt>
        <dd class="font-mono text-base font-semibold tabular-nums">{{ row.count }}</dd>
      </div>
    </dl>
  </Card>
</template>
