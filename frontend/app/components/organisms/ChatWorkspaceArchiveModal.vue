<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { ChatError } from '~/lib/chat-history'
import { formatDateTimeDe } from '~/lib/format-cache'

export interface ChatArchiveItemView {
  id: string
  source: string
  source_exported_at: string
  imported_at: string
  message_count: number
}

export interface ChatArchiveFeedbackView {
  tone: 'success' | 'destructive'
  text: string
}

defineProps<{
  open: boolean
  roomTitle: string
  items: ChatArchiveItemView[]
  loading: boolean
  error?: ChatError
  busy: string
  feedback?: ChatArchiveFeedbackView
  confirmDeleteId: string
}>()

const emit = defineEmits<{
  'update:open': [open: boolean]
  'export-transcript': [format: 'md' | 'csv']
  'export-archive': []
  refresh: []
  'request-delete': [archiveId: string]
  'cancel-delete': []
  'confirm-delete': [archiveId: string]
}>()
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!busy"
    title="Chat-Archive"
    :description="`Signiertes Archiv für „${roomTitle}“ herunterladen oder gespeicherte Archive verwalten.`"
    :ui="{
      content: 'max-h-[92dvh] w-[min(42rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <div class="grid min-w-0 gap-4">
        <UAlert
          v-if="feedback"
          :color="feedback.tone === 'destructive' ? 'error' : 'success'"
          variant="subtle"
          :role="feedback.tone === 'destructive' ? 'alert' : 'status'"
          :description="feedback.text"
        />
        <div class="flex flex-wrap items-center justify-between gap-2">
          <p class="text-sm text-muted-foreground">
            Exportiert maximal 2.000 Nachrichten (bis 8 MiB) als signierte JSON-Datei.
          </p>
          <div class="flex flex-wrap gap-1.5">
            <ExportButton
              format="csv"
              size="sm"
              :disabled="!!busy || loading"
              @click="emit('export-transcript', 'csv')"
            >
              {{ busy === 'transcript-csv' ? 'Wird erstellt …' : 'Transkript (CSV)' }}
            </ExportButton>
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-download"
              class="rounded-full"
              :disabled="!!busy || loading"
              @click="emit('export-transcript', 'md')"
            >
              {{ busy === 'transcript-md' ? 'Wird erstellt …' : 'Transkript (Markdown)' }}
            </UButton>
            <UButton
              color="primary"
              variant="solid"
              size="sm"
              icon="i-lucide-download"
              class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
              :disabled="!!busy || loading"
              @click="emit('export-archive')"
            >
              {{ busy === 'export' ? 'Wird erstellt …' : 'Archiv exportieren (JSON)' }}
            </UButton>
          </div>
        </div>
        <div class="grid min-w-0 gap-2">
          <div class="flex items-center justify-between gap-2">
            <h3 class="font-display text-sm font-semibold">Gespeicherte Archive</h3>
            <UButton
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              :disabled="loading || !!busy"
              @click="emit('refresh')"
            >
              Aktualisieren
            </UButton>
          </div>
          <AsyncState v-if="loading" state="loading" />
          <AsyncState v-else-if="error" :state="error" @retry="emit('refresh')" />
          <p v-else-if="!items.length" class="text-sm text-muted-foreground">
            Keine gespeicherten Archive für dieses Gespräch vorhanden.
          </p>
          <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline">
            <li
              v-for="item in items"
              :key="item.id"
              class="grid gap-2 p-3 text-sm sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center"
            >
              <div class="grid min-w-0 gap-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="font-medium wrap-anywhere">{{ item.source }}</span>
                  <UBadge color="neutral" variant="subtle" class="tabular-nums"
                    >{{ item.message_count }} Nachrichten</UBadge
                  >
                </div>
                <p class="text-xs text-muted-foreground tabular-nums">
                  Exportiert: {{ formatDateTimeDe(item.source_exported_at) }} · Gespeichert:
                  {{ formatDateTimeDe(item.imported_at) }}
                </p>
              </div>
              <div class="flex flex-wrap items-center gap-1.5">
                <template v-if="confirmDeleteId === item.id">
                  <UButton
                    size="sm"
                    color="error"
                    variant="solid"
                    class="rounded-full"
                    :disabled="!!busy"
                    @click="emit('confirm-delete', item.id)"
                  >
                    {{ busy === item.id ? 'Löscht …' : 'Löschen bestätigen' }}
                  </UButton>
                  <UButton
                    size="sm"
                    color="neutral"
                    variant="outline"
                    class="rounded-full"
                    :disabled="!!busy"
                    @click="emit('cancel-delete')"
                  >
                    Abbrechen
                  </UButton>
                </template>
                <UButton
                  v-else
                  size="sm"
                  color="neutral"
                  variant="outline"
                  icon="i-lucide-trash-2"
                  class="rounded-full"
                  :aria-label="`Archiv ${item.id} löschen`"
                  :disabled="!!busy"
                  @click="emit('request-delete', item.id)"
                >
                  Löschen
                </UButton>
              </div>
            </li>
          </ul>
        </div>
      </div>
    </template>
  </UModal>
</template>
