<script setup lang="ts">
import { computed, ref } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import { actions, states, type Action, type SupportTicket } from '~/lib/support'
import { portalCardClass } from '~/lib/tones'

export interface AttachmentPreview {
  id: string
  name: string
  kind: 'image' | 'pdf' | 'text'
  url?: string
  text?: string
}

const props = defineProps<{
  messages: SupportTicket['messages']
  attachments: SupportTicket['attachments']
  events: SupportTicket['events']
  isStaff?: boolean
  busy: boolean
  loading: boolean
  preview?: AttachmentPreview
  previewLoadingId?: string
}>()

const emit = defineEmits<{
  download: [item: SupportTicket['attachments'][number]]
  preview: [item: SupportTicket['attachments'][number]]
  closePreview: []
}>()

const query = ref('')
const internalOnly = ref(false)
const showFilters = computed(() => props.messages.length >= 4)
const filteredMessages = computed(() => {
  if (!showFilters.value) return props.messages
  const text = query.value.trim().toLocaleLowerCase('de')
  return props.messages.filter((entry) => {
    if (props.isStaff && internalOnly.value && !entry.internal) return false
    if (!text) return true
    return (
      entry.body.toLocaleLowerCase('de').includes(text) ||
      entry.author_name.toLocaleLowerCase('de').includes(text)
    )
  })
})

function statusLabel(raw: string | null | undefined) {
  if (!raw) return ''
  return states[raw as SupportTicket['status']] ?? raw
}
function isPreviewable(name: string) {
  return /\.(pdf|png|jpe?g|webp|txt)$/i.test(name)
}
</script>
<template>
  <section v-if="messages.length" class="grid min-w-0 gap-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">Verlauf</h3>
      <div v-if="showFilters" class="flex min-w-0 flex-wrap items-center gap-2">
        <SearchField
          v-model="query"
          class="min-w-44 flex-1 sm:w-60 sm:flex-none"
          label="Verlauf durchsuchen"
          placeholder="Nachrichten filtern"
        />
        <div
          v-if="isStaff"
          role="group"
          aria-label="Notizen filtern"
          class="flex flex-wrap items-center gap-1.5"
        >
          <UButton
            type="button"
            size="sm"
            :color="!internalOnly ? 'primary' : 'neutral'"
            :variant="!internalOnly ? 'subtle' : 'outline'"
            class="rounded-full"
            :aria-pressed="!internalOnly"
            @click="internalOnly = false"
            >Alle</UButton
          >
          <UButton
            type="button"
            size="sm"
            :color="internalOnly ? 'primary' : 'neutral'"
            :variant="internalOnly ? 'subtle' : 'outline'"
            class="rounded-full"
            :aria-pressed="internalOnly"
            @click="internalOnly = true"
            >Nur interne Notizen</UButton
          >
        </div>
      </div>
    </div>
    <p v-if="!filteredMessages.length" class="text-sm text-muted-foreground">Keine passenden Nachrichten.</p>
    <UCard
      v-for="entry in filteredMessages"
      :key="entry.id"
      :class="
        portalCardClass({
          accent: entry.internal ? 'yellow' : 'blue',
          surface: entry.internal ? 'tinted' : 'default',
        })
      "
      :ui="{ root: 'list-row-virtual', body: 'grid min-w-0 gap-1.5 p-4 wrap-anywhere' }"
    >
      <div v-if="entry.internal">
        <UBadge color="warning" variant="subtle">Interne Notiz</UBadge>
      </div>
      <span class="text-sm text-muted-foreground tabular-nums"
        >{{ entry.author_name }} · {{ formatDateTimeDe(entry.created_at) }}</span
      >
      <p class="whitespace-pre-wrap text-sm leading-relaxed">{{ entry.body }}</p>
    </UCard>
  </section>
  <div v-if="attachments.length" class="grid min-w-0 gap-2">
    <strong class="font-display text-sm font-semibold">Anhänge</strong>
    <div class="flex flex-wrap gap-2">
      <div v-for="item in attachments" :key="item.id" class="flex max-w-full flex-wrap items-center gap-1.5">
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="h-auto max-w-full rounded-full whitespace-normal wrap-anywhere"
          :disabled="busy || loading"
          @click="emit('download', item)"
          >{{ item.internal ? 'Intern · ' : '' }}{{ item.name }}</UButton
        >
        <UButton
          v-if="isPreviewable(item.name)"
          color="neutral"
          variant="ghost"
          size="sm"
          icon="i-lucide-eye"
          class="rounded-full"
          :aria-label="`Vorschau: ${item.name}`"
          :disabled="busy || loading || previewLoadingId === item.id"
          @click="emit('preview', item)"
        >
          {{ previewLoadingId === item.id ? 'Lädt …' : 'Vorschau' }}
        </UButton>
      </div>
    </div>
    <UCard
      v-if="preview"
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <strong class="min-w-0 truncate text-sm font-semibold wrap-anywhere">{{ preview.name }}</strong>
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          icon="i-lucide-x"
          class="rounded-full"
          aria-label="Vorschau schließen"
          @click="emit('closePreview')"
        >
          Schließen
        </UButton>
      </div>
      <img
        v-if="preview.kind === 'image' && preview.url"
        :src="preview.url"
        :alt="preview.name"
        class="max-h-96 w-auto max-w-full rounded-xl object-contain"
      />
      <iframe
        v-else-if="preview.kind === 'pdf' && preview.url"
        :src="preview.url"
        :title="preview.name"
        referrerpolicy="no-referrer"
        class="h-96 w-full rounded-xl border border-hairline"
      />
      <pre
        v-else-if="preview.kind === 'text'"
        class="max-h-80 overflow-auto rounded-xl border border-hairline bg-surface-muted/40 p-3 text-xs whitespace-pre-wrap wrap-anywhere"
        >{{ preview.text }}</pre>
    </UCard>
  </div>
  <PortalDisclosure v-if="events.length" label="Änderungshistorie">
    <ul class="grid gap-2 py-2 text-sm">
      <li v-for="event in events" :key="event.id" class="list-row-virtual tabular-nums wrap-anywhere">
        {{ formatDateTimeDe(event.created_at) }} · {{ event.actor_name }} ·
        {{ actions[event.action as Action] ?? event.action }}
        {{ statusLabel(event.new_status) }}
        {{ event.reason }}
      </li>
    </ul>
  </PortalDisclosure>
</template>
