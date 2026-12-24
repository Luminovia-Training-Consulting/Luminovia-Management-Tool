<script setup lang="ts">
import { Check, Link2 } from 'lucide-vue-next'
import { onScopeDispose, ref } from 'vue'
import { states, type AnnouncementSummary, type NoticeChange } from '~/lib/announcements'
import { formatDateTimeDe } from '~/lib/format-cache'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'

const props = defineProps<{
  row: AnnouncementSummary
  busy: boolean
  selected?: boolean
  canDelete?: boolean
}>()
const emit = defineEmits<{
  open: [mode: NoticeChange['action'], row: AnnouncementSummary]
  'toggle-select': [id: string]
  duplicate: [row: AnnouncementSummary]
  'permanent-delete': [row: AnnouncementSummary]
}>()
const copied = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copyTimer))
async function copyReaderLink() {
  const revisionId = props.row.published_revision_id
  if (!revisionId || typeof window === 'undefined' || !navigator.clipboard?.writeText) return
  try {
    const url = new URL('/announcements?revision=' + revisionId, window.location.origin).toString()
    await navigator.clipboard.writeText(url)
    copied.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    /* Clipboard access may be denied in restricted browser contexts. */
  }
}
</script>
<template>
  <Card
    :accent="row.state === 'published' ? 'mint' : row.state === 'archived' ? 'slate' : 'peach'"
    class="list-row-virtual space-y-3 rounded-2xl wrap-anywhere"
  >
    <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
      <Checkbox
        :model-value="!!selected"
        :disabled="busy"
        :aria-label="'Ankündigung auswählen: ' + row.title_de"
        class="shrink-0"
        @update:model-value="emit('toggle-select', row.id)"
      />
      <Badge
        :variant="row.state === 'published' ? 'success' : row.state === 'archived' ? 'neutral' : 'warning'"
        >{{ states[row.state] }}</Badge
      >
      <Badge v-if="row.state === 'published' && row.has_draft" variant="info">neuer Entwurf</Badge>
      <span class="tabular-nums">{{ formatDateTimeDe(row.updated_at) }}</span>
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
      <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="emit('duplicate', row)"
        >Duplizieren</Button
      >
      <Button
        v-if="row.state === 'published' && row.published_revision_id"
        variant="ghost"
        size="sm"
        shape="pill"
        @click="copyReaderLink"
      >
        <Check v-if="copied" class="size-3.5" aria-hidden="true" />
        <Link2 v-else class="size-3.5" aria-hidden="true" />
        {{ copied ? 'Link kopiert' : 'Link kopieren' }}
      </Button>
      <Button
        v-if="canDelete"
        variant="ghost"
        size="sm"
        shape="pill"
        class="text-destructive"
        :disabled="busy"
        @click="emit('permanent-delete', row)"
        >Endgültig löschen</Button
      >
    </div>
  </Card>
</template>
