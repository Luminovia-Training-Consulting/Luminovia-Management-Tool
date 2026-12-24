<script setup lang="ts">
import { onScopeDispose, ref } from 'vue'
import { states, type AnnouncementSummary, type NoticeChange } from '~/lib/announcements'
import { formatDateTimeDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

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
  <UCard
    :class="[
      portalCardClass({
        accent: row.state === 'published' ? 'mint' : row.state === 'archived' ? 'slate' : 'peach',
      }),
      'list-row-virtual rounded-2xl wrap-anywhere',
    ]"
    :ui="{ body: 'space-y-3' }"
  >
    <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
      <UCheckbox
        :model-value="!!selected"
        :disabled="busy"
        :aria-label="'Ankündigung auswählen: ' + row.title_de"
        class="shrink-0"
        @update:model-value="emit('toggle-select', row.id)"
      />
      <UBadge
        :color="row.state === 'published' ? 'success' : row.state === 'archived' ? 'neutral' : 'warning'"
        :variant="row.state === 'archived' ? 'outline' : 'soft'"
        >{{ states[row.state] }}</UBadge
      >
      <UBadge v-if="row.state === 'published' && row.has_draft" color="info" variant="soft"
        >neuer Entwurf</UBadge
      >
      <span class="tabular-nums">{{ formatDateTimeDe(row.updated_at) }}</span>
    </div>
    <h3 class="font-display text-lg font-semibold">{{ row.title_de }}</h3>
    <div class="flex flex-wrap gap-2">
      <template v-if="row.state !== 'archived'">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('open', 'save', row)"
          >Bearbeiten</UButton
        >
        <UButton
          v-if="row.has_draft"
          type="button"
          color="primary"
          variant="solid"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('open', 'publish', row)"
          >Veröffentlichen</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('open', 'archive', row)"
          >Archivieren</UButton
        ></template
      >
      <UButton
        v-else
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('open', 'recover', row)"
        >Wiederherstellen</UButton
      >
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('duplicate', row)"
        >Duplizieren</UButton
      >
      <UButton
        v-if="row.state === 'published' && row.published_revision_id"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :icon="copied ? 'i-lucide-check' : 'i-lucide-link-2'"
        @click="copyReaderLink"
      >
        {{ copied ? 'Link kopiert' : 'Link kopieren' }}
      </UButton>
      <UButton
        v-if="canDelete"
        type="button"
        color="error"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('permanent-delete', row)"
        >Endgültig löschen</UButton
      >
    </div>
  </UCard>
</template>
