<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import { chatArchiveSourceLabel, type ChatArchivePage } from '~/composables/chat/useChatArchives'
import { formatDateTimeDe } from '~/lib/format-cache'

defineProps<{
  page: ChatArchivePage | null
  loading: boolean
  error: string
  lookingAtOlder: boolean
}>()

const emit = defineEmits<{
  back: []
  'load-older': [archiveId: string, beforePosition: number]
  'load-newest': [archiveId: string]
}>()
</script>

<template>
  <section class="grid min-w-0 gap-3" aria-label="Archivansicht">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="grid min-w-0 gap-1">
        <h3 v-if="page" class="font-display text-sm font-semibold tabular-nums">
          Archiv vom {{ formatDateTimeDe(page.archive.source_exported_at) }}
        </h3>
        <div v-if="page" class="flex flex-wrap items-center gap-1.5">
          <UBadge :color="page.archive.source === 'portal' ? 'success' : 'warning'" variant="subtle">
            {{ chatArchiveSourceLabel(page.archive.source) }}
          </UBadge>
          <UBadge color="neutral" variant="subtle" class="tabular-nums">
            {{ page.archive.message_count }} Nachrichten
          </UBadge>
        </div>
      </div>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-arrow-left"
        class="rounded-full"
        :disabled="loading"
        @click="emit('back')"
      >
        Zur Archivübersicht
      </UButton>
    </div>

    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <AsyncState v-else-if="loading && !page" state="loading" variant="rows" :count="3" />

    <template v-else-if="page">
      <p v-if="!page.messages.length" class="text-sm text-muted">
        Keine sichtbaren Nachrichten auf dieser Archivseite.
      </p>
      <ol
        v-else
        class="grid max-h-[50dvh] gap-2 overflow-y-auto overscroll-contain rounded-xl border border-hairline p-3"
      >
        <li
          v-for="message in page.messages"
          :key="message.id"
          class="grid gap-1 rounded-lg border border-hairline/70 bg-surface-muted/30 p-3 text-sm"
        >
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
            <strong class="font-medium wrap-anywhere">
              {{ message.sender_name || 'Archivierter Name unbekannt' }}
            </strong>
            <time class="text-muted tabular-nums" :datetime="message.created_at">
              {{ formatDateTimeDe(message.created_at) }}
            </time>
          </div>
          <p class="whitespace-pre-wrap wrap-anywhere text-default">{{ message.body }}</p>
          <div
            v-if="message.edited_at || message.reply_to_id || message.attachment || message.reactions.length"
            class="flex flex-wrap gap-1.5 pt-1"
          >
            <UBadge v-if="message.edited_at" color="neutral" variant="subtle" class="tabular-nums">
              Bearbeitet: {{ formatDateTimeDe(message.edited_at) }}
            </UBadge>
            <UBadge v-if="message.reply_to_id" color="neutral" variant="subtle">Antwort</UBadge>
            <UBadge v-if="message.attachment" color="neutral" variant="subtle" icon="i-lucide-paperclip">
              {{ message.attachment.name }}
            </UBadge>
            <UBadge v-if="message.reactions.length" color="neutral" variant="subtle">
              {{ message.reactions.map((item) => `${item.emoji} ${item.count}`).join(' · ') }}
            </UBadge>
          </div>
        </li>
      </ol>

      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="page.next_before_position !== null"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-chevron-left"
          class="rounded-full"
          :loading="loading"
          :disabled="loading"
          @click="emit('load-older', page.archive.id, page.next_before_position)"
        >
          Ältere Archivnachrichten
        </UButton>
        <UButton
          v-if="lookingAtOlder"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-chevrons-right"
          class="rounded-full"
          :loading="loading"
          :disabled="loading"
          @click="emit('load-newest', page.archive.id)"
        >
          Neueste Archivnachrichten
        </UButton>
      </div>
    </template>
  </section>
</template>
