<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import type { JobError } from '~/lib/jobs'
import { eventLabels, type AssignmentEvent } from '~/lib/orders'

defineProps<{
  open: boolean
  canManageJobs: boolean
  status?: JobError | 'loading'
  rows: AssignmentEvent[]
  page: number
  more: boolean
}>()
const emit = defineEmits<{
  toggle: []
  retry: []
  pageChange: [delta: number]
}>()
</script>
<template>
  <section class="space-y-3 border-t border-hairline/80 p-4">
    <Button variant="outline" shape="pill" :aria-expanded="open" @click="emit('toggle')"
      >Auftragsverlauf</Button
    >
    <template v-if="open">
      <p v-if="canManageJobs" class="text-xs text-muted-foreground">
        Der Verlauf umfasst auch Änderungen an Aufträgen, die du verwaltest.
      </p>
      <AsyncState v-if="status" :state="status" @retry="emit('retry')" />
      <p v-else-if="!rows.length" class="text-sm text-muted-foreground">Keine Änderungen vorhanden.</p>
      <ol v-else class="divide-y divide-hairline/80 text-sm">
        <li v-for="entry in rows" :key="entry.id" class="space-y-1 py-3">
          <strong>{{ entry.job_claims.jobs.title }}</strong>
          <p class="text-xs text-muted-foreground tabular-nums">
            {{ eventLabels[entry.event_type] }} · {{ new Date(entry.created_at).toLocaleString('de-DE') }}
          </p>
        </li>
      </ol>
      <div class="flex flex-wrap gap-2">
        <Button v-if="page" variant="outline" shape="pill" @click="emit('pageChange', -1)"
          >Neuere Ereignisse</Button
        >
        <Button v-if="more" variant="outline" shape="pill" @click="emit('pageChange', 1)"
          >Ältere Ereignisse</Button
        >
      </div>
    </template>
  </section>
</template>
