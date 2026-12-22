<script setup lang="ts">
import { states, type AnnouncementSummary, type NoticeChange } from '~/lib/announcements'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'

defineProps<{ row: AnnouncementSummary; busy: boolean }>()
const emit = defineEmits<{ open: [mode: NoticeChange['action'], row: AnnouncementSummary] }>()
</script>
<template>
  <Card
    :accent="row.state === 'published' ? 'mint' : row.state === 'archived' ? 'slate' : 'peach'"
    class="space-y-3 rounded-2xl wrap-anywhere"
  >
    <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
      <Badge
        :variant="row.state === 'published' ? 'success' : row.state === 'archived' ? 'neutral' : 'warning'"
        >{{ states[row.state] }}</Badge
      >
      <Badge v-if="row.state === 'published' && row.has_draft" variant="info">neuer Entwurf</Badge>
      <span class="tabular-nums">{{ new Date(row.updated_at).toLocaleString('de-DE') }}</span>
    </div>
    <h3 class="font-display text-lg font-semibold">{{ row.title_de }}</h3>
    <div class="flex flex-wrap gap-2">
      <template v-if="row.state !== 'archived'">
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="emit('open', 'save', row)"
          >Bearbeiten</Button
        >
        <Button
          v-if="row.has_draft"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="emit('open', 'publish', row)"
          >Veröffentlichen</Button
        >
        <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="emit('open', 'archive', row)"
          >Archivieren</Button
        ></template
      >
      <Button
        v-else
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="emit('open', 'recover', row)"
        >Wiederherstellen</Button
      >
    </div>
  </Card>
</template>
