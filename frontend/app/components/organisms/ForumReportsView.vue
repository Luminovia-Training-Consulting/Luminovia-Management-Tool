<script setup lang="ts">
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { ForumAction, ForumContext } from '~/lib/forum'

defineProps<{
  reports: ForumContext['reports']
  directory: LocationQueryRaw
  busy: boolean
}>()

defineEmits<{
  action: [input: ForumAction]
}>()
</script>

<template>
  <h3 class="font-display text-xl font-semibold">Meldungen</h3>
  <AsyncState v-if="!reports.length" state="empty" />
  <Card v-for="r in reports" :key="r.id" accent="peach" class="space-y-3 rounded-2xl">
    <p class="text-sm text-muted-foreground tabular-nums">
      {{ r.reporter_name || 'Mitglied' }} · {{ formatDateTimeDe(r.created_at) }}
    </p>
    <p class="text-sm wrap-anywhere">{{ r.reason }}</p>
    <div class="flex flex-wrap gap-2">
      <Button as-child variant="outline" size="sm" shape="pill">
        <RouterLink :to="{ query: { ...directory, thread: r.thread_id }, hash: '#post-' + r.post_id }"
          >Zum Beitrag</RouterLink
        >
      </Button>
      <Button
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="$emit('action', { action: 'resolve', id: r.id })"
        >{{ r.status === 'resolved' ? 'Wieder öffnen' : 'Als erledigt markieren' }}</Button
      >
    </div>
  </Card>
</template>
