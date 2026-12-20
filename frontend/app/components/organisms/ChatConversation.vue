<script setup lang="ts">
import { Archive, ArchiveRestore, ArrowLeft, Mail, MailOpen, RefreshCw, Send, X } from 'lucide-vue-next'
import { nextTick, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatMessageRow from '~/components/molecules/ChatMessageRow.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import type { ChatAction } from '~/lib/chat-actions'
import { chatKinds, type ChatError, type ChatRoom, type ChatMessage } from '~/lib/chat-history'

const props = defineProps<{
  room: ChatRoom
  actor: string
  messages: ChatMessage[]
  more: boolean
  loading: boolean
  failure?: ChatError
  action?: ChatAction
  notice: string
  reply?: ChatMessage
  archiveAvailable: boolean
}>()
const draft = defineModel<string>('draft', { required: true })
defineEmits<{
  close: []
  refresh: []
  older: []
  reply: [id?: string]
  act: [action: ChatAction, id?: string]
}>()
const viewport = ref<HTMLElement>()

// Keep the same message in view when older messages are prepended.
watch(
  () => props.messages,
  async (current, previous) => {
    const box = viewport.value
    if (!box || !current.length) return
    const prepend = previous.length > 0 && current.length > previous.length
    const anchor = box.scrollHeight - box.scrollTop
    await nextTick()
    if (viewport.value === box) box.scrollTop = box.scrollHeight - (prepend ? anchor : 0)
  },
)
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-1 flex-col" :aria-label="room.title">
    <header class="flex items-center gap-2 border-b p-3">
      <Button variant="ghost" size="icon" aria-label="Zurück zur Chatliste" @click="$emit('close')">
        <ArrowLeft aria-hidden="true" />
      </Button>
      <div class="min-w-0 flex-1">
        <h2 class="truncate text-base font-semibold">{{ room.title }}</h2>
        <p class="truncate text-xs text-muted-foreground">
          {{ chatKinds[room.kind] }}{{ room.archived ? ' · Archiv' : '' }}
        </p>
      </div>

      <Button
        variant="ghost"
        size="icon"
        aria-label="Nachrichten aktualisieren"
        :disabled="loading || !!action"
        @click="$emit('refresh')"
      >
        <RefreshCw aria-hidden="true" />
      </Button>
    </header>
    <div class="flex flex-wrap gap-1 border-b px-3 py-1">
      <Button
        size="sm"
        variant="ghost"
        :disabled="loading || !!action || !!failure"
        @click="$emit('act', 'read')"
      >
        <component :is="room.unread ? MailOpen : Mail" aria-hidden="true" />
        {{ room.unread ? 'Als gelesen markieren' : 'Als ungelesen markieren' }}
      </Button>
      <Button
        v-if="archiveAvailable && (room.kind === 'dm' || room.kind === 'topic')"
        size="sm"
        variant="ghost"
        :disabled="!!action"
        @click="$emit('act', 'archive')"
      >
        <component :is="room.archived ? ArchiveRestore : Archive" aria-hidden="true" />
        {{ room.archived ? 'Aus Archiv holen' : 'Archivieren' }}
      </Button>
    </div>
    <div
      ref="viewport"
      tabindex="0"
      aria-label="Nachrichtenverlauf"
      class="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted/30 p-4"
    >
      <AsyncState v-if="failure" :state="failure" @retry="$emit('refresh')" />
      <AsyncState v-else-if="loading && !messages.length" state="loading" />
      <AsyncState v-else-if="!messages.length" state="empty" message="Noch keine Nachrichten." />
      <template v-else>
        <div v-if="more" class="mb-4 flex justify-center">
          <Button size="sm" variant="outline" :disabled="loading" @click="$emit('older')">{{
            loading ? 'Wird geladen …' : 'Ältere Nachrichten'
          }}</Button>
        </div>
        <ol class="space-y-3">
          <ChatMessageRow
            v-for="message in messages"
            :key="message.id"
            :message="message"
            :mine="message.sender_id === actor"
            :busy="!!action"
            @download="$emit('act', 'download', $event)"
            @reply="$emit('reply', $event)"
          />
        </ol>
      </template>
    </div>
    <form class="space-y-2 border-t p-3" @submit.prevent="$emit('act', 'send')">
      <div v-if="reply" class="flex items-center justify-between gap-2 rounded-md bg-muted px-2 text-xs">
        <p class="truncate">Antwort an {{ reply.sender_name }} · {{ reply.body || 'Anhang' }}</p>
        <Button
          size="icon"
          variant="ghost"
          :disabled="!!action"
          aria-label="Antwort abbrechen"
          @click="$emit('reply')"
          ><X aria-hidden="true"
        /></Button>
      </div>
      <p v-if="notice" role="status" class="text-sm text-muted-foreground">{{ notice }}</p>
      <div class="flex items-end gap-2">
        <Textarea
          v-model="draft"
          rows="2"
          class="min-h-16 max-h-40"
          aria-label="Nachricht"
          placeholder="Nachricht schreiben"
          maxlength="8000"
          :disabled="!!action || !!failure"
        />
        <Button
          type="submit"
          size="icon"
          aria-label="Nachricht senden"
          :disabled="!!action || !!failure || !draft.trim() || loading"
        >
          <Send aria-hidden="true" />
        </Button>
      </div>
    </form>
  </section>
</template>
