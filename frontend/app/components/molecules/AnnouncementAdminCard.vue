<script setup lang="ts">
import { states, type AnnouncementSummary, type NoticeChange } from '~/lib/announcements'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'

defineProps<{ row: AnnouncementSummary; busy: boolean }>()
const emit = defineEmits<{ open: [mode: NoticeChange['action'], row: AnnouncementSummary] }>()
</script>
<template>
  <Card class="space-y-3 [overflow-wrap:anywhere]">
    <div class="text-sm text-muted-foreground">
      {{ states[row.state] }} {{ row.state === 'published' && row.has_draft ? '· neuer Entwurf' : '' }} ·
      {{ new Date(row.updated_at).toLocaleString('de-DE') }}
    </div>
    <h2 class="text-lg font-semibold">{{ row.title_de }}</h2>
    <div class="flex flex-wrap gap-2">
      <template v-if="row.state !== 'archived'">
        <Button variant="outline" :disabled="busy" @click="emit('open', 'save', row)">Bearbeiten</Button>
        <Button v-if="row.has_draft" :disabled="busy" @click="emit('open', 'publish', row)"
          >Veröffentlichen</Button
        >
        <Button variant="ghost" :disabled="busy" @click="emit('open', 'archive', row)"
          >Archivieren</Button
        ></template
      >
      <Button v-else variant="outline" :disabled="busy" @click="emit('open', 'recover', row)"
        >Wiederherstellen</Button
      >
    </div>
  </Card>
</template>
