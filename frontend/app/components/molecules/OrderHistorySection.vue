<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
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
  <section class="border-t border-hairline/80 p-4">
    <UCollapsible :open="open" class="space-y-3" @update:open="emit('toggle')">
      <UButton color="neutral" variant="outline" class="rounded-full">Auftragsverlauf</UButton>
      <template #content>
        <div class="space-y-3">
          <p v-if="canManageJobs" class="text-xs text-muted">
            Der Verlauf umfasst auch Änderungen an Aufträgen, die du verwaltest.
          </p>
          <AsyncState v-if="status" :state="status" @retry="emit('retry')" />
          <p v-else-if="!rows.length" class="text-sm text-muted">Keine Änderungen vorhanden.</p>
          <ol v-else class="divide-y divide-hairline/80 text-sm">
            <li v-for="entry in rows" :key="entry.id" class="space-y-1 py-3">
              <strong>{{ entry.job_claims.jobs.title }}</strong>
              <p class="text-xs text-muted tabular-nums">
                {{ eventLabels[entry.event_type] }} · {{ new Date(entry.created_at).toLocaleString('de-DE') }}
              </p>
            </li>
          </ol>
          <div class="flex flex-wrap gap-2">
            <UButton
              v-if="page"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="emit('pageChange', -1)"
              >Neuere Ereignisse</UButton
            >
            <UButton
              v-if="more"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="emit('pageChange', 1)"
              >Ältere Ereignisse</UButton
            >
          </div>
        </div>
      </template>
    </UCollapsible>
  </section>
</template>
