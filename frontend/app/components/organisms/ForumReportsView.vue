<script setup lang="ts">
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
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
  <h2 class="text-xl font-medium">Meldungen</h2>
  <AsyncState v-if="!reports.length" state="empty" />
  <Card v-for="r in reports" :key="r.id" class="space-y-2">
    <p class="text-sm text-muted-foreground">
      {{ r.reporter_name || 'Mitglied' }} · {{ new Date(r.created_at).toLocaleString('de-DE') }}
    </p>
    <p>{{ r.reason }}</p>
    <div class="flex flex-wrap gap-2">
      <Button as-child variant="outline">
        <RouterLink :to="{ query: { ...directory, thread: r.thread_id }, hash: '#post-' + r.post_id }"
          >Zum Beitrag</RouterLink
        >
      </Button>
      <Button :disabled="busy" @click="$emit('action', { action: 'resolve', id: r.id })">{{
        r.status === 'resolved' ? 'Wieder öffnen' : 'Als erledigt markieren'
      }}</Button>
    </div>
  </Card>
</template>
