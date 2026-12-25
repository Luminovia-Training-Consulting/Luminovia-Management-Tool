<script setup lang="ts">
import { computed, defineAsyncComponent, inject } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { CHAT_ARCHIVES_KEY } from '~/composables/chat/useChatArchives'
import type { ChatError } from '~/lib/chat-history'
import { formatDateTimeDe } from '~/lib/format-cache'

const ChatArchiveImportPanel = defineAsyncComponent(
  () => import('~/components/organisms/ChatArchiveImportPanel.vue'),
)
const ChatArchiveReader = defineAsyncComponent(() => import('~/components/organisms/ChatArchiveReader.vue'))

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

const props = defineProps<{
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

const archives = inject(CHAT_ARCHIVES_KEY, null)
const isReaderActive = computed(() =>
  Boolean(
    archives && (archives.readerPage.value || archives.readerLoading.value || archives.readerError.value),
  ),
)
const anyBusy = computed(() => Boolean(props.busy || archives?.importBusy.value))

function onCloseReader() {
  archives?.closeArchiveReader()
}
function onLoadOlder(id: string, pos: number) {
  if (archives) void archives.openArchive(id, pos)
}
function onLoadNewest(id: string) {
  if (archives) void archives.openArchive(id, null)
}
function onSelectImportFile(file: File) {
  if (archives) void archives.stageImportFile(file)
}
function onConfirmImport() {
  if (archives) void archives.confirmImport()
}
function onCancelImport() {
  archives?.clearStagedImport()
}
function onOpenArchive(id: string) {
  if (archives) void archives.openArchive(id, null)
}
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!anyBusy"
    title="Chat-Archive"
    :description="`Signiertes Archiv für „${roomTitle}“ exportieren, importieren oder lesen.`"
    :ui="{
      content: 'max-h-[92dvh] w-[min(48rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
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

        <ChatArchiveReader
          v-if="archives && isReaderActive"
          :page="archives.readerPage.value"
          :loading="archives.readerLoading.value"
          :error="archives.readerError.value"
          :looking-at-older="archives.lookingAtOlder.value"
          @back="onCloseReader"
          @load-older="onLoadOlder"
          @load-newest="onLoadNewest"
        />

        <template v-else>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="grid gap-1 text-sm text-muted">
              <p>Exportiert maximal 2.000 Nachrichten (bis 8 MiB) als signierte JSON-Datei.</p>
              <p class="text-xs">
                Hinweis: Transkript-Exporte (CSV und Markdown) umfassen maximal die 400 neuesten Nachrichten.
              </p>
            </div>
            <div class="flex flex-wrap gap-1.5">
              <ExportButton
                format="csv"
                size="sm"
                :disabled="anyBusy || loading"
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
                :disabled="anyBusy || loading"
                @click="emit('export-transcript', 'md')"
              >
                {{ busy === 'transcript-md' ? 'Wird erstellt …' : 'Transkript (Markdown)' }}
              </UButton>
              <UButton
                color="primary"
                variant="solid"
                size="sm"
                icon="i-lucide-download"
                class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
                :disabled="anyBusy || loading"
                @click="emit('export-archive')"
              >
                {{ busy === 'export' ? 'Wird erstellt …' : 'Archiv exportieren (JSON)' }}
              </UButton>
            </div>
          </div>

          <ChatArchiveImportPanel
            v-if="archives"
            :staged="archives.stagedImport.value"
            :busy="archives.importBusy.value"
            :disabled="Boolean(busy) && busy !== 'import'"
            :error="archives.importError.value"
            @select-file="onSelectImportFile"
            @confirm="onConfirmImport"
            @cancel="onCancelImport"
          />

          <div class="grid min-w-0 gap-2">
            <div class="flex items-center justify-between gap-2">
              <h3 class="font-display text-sm font-semibold">Gespeicherte Archive</h3>
              <UButton
                color="neutral"
                variant="ghost"
                size="sm"
                class="rounded-full"
                :disabled="loading || anyBusy"
                @click="emit('refresh')"
              >
                Aktualisieren
              </UButton>
            </div>
            <AsyncState v-if="loading" state="loading" />
            <AsyncState v-else-if="error" :state="error" @retry="emit('refresh')" />
            <p v-else-if="!items.length" class="text-sm text-muted">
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
                  <p class="text-xs text-muted tabular-nums">
                    Exportiert: {{ formatDateTimeDe(item.source_exported_at) }} · Gespeichert:
                    {{ formatDateTimeDe(item.imported_at) }}
                  </p>
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
                  <UButton
                    v-if="archives && confirmDeleteId !== item.id"
                    size="sm"
                    color="neutral"
                    variant="outline"
                    icon="i-lucide-book-open"
                    class="rounded-full"
                    :disabled="anyBusy"
                    @click="onOpenArchive(item.id)"
                  >
                    Öffnen
                  </UButton>
                  <template v-if="confirmDeleteId === item.id">
                    <UButton
                      size="sm"
                      color="error"
                      variant="solid"
                      class="rounded-full"
                      :disabled="anyBusy"
                      @click="emit('confirm-delete', item.id)"
                    >
                      {{ busy === item.id ? 'Löscht …' : 'Löschen bestätigen' }}
                    </UButton>
                    <UButton
                      size="sm"
                      color="neutral"
                      variant="outline"
                      class="rounded-full"
                      :disabled="anyBusy"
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
                    :disabled="anyBusy"
                    @click="emit('request-delete', item.id)"
                  >
                    Löschen
                  </UButton>
                </div>
              </li>
            </ul>
          </div>
        </template>
      </div>
    </template>
  </UModal>
</template>
