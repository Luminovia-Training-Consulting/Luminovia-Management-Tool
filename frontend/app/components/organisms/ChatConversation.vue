<script setup lang="ts">
import {
  Archive,
  ArchiveRestore,
  ArrowLeft,
  Mail,
  MailOpen,
  Bell,
  BellOff,
  Pin,
  PinOff,
  RefreshCw,
  Send,
  X,
} from 'lucide-vue-next'
import { Paperclip, AtSign, Settings2 } from 'lucide-vue-next'
import { acceptedFiles } from '~/lib/document-upload'
import FilePicker from '~/components/ui/FilePicker.vue'
import { nextTick, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatMessageRow from '~/components/molecules/ChatMessageRow.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import type { ChatAction, ChatAttachment } from '~/lib/chat-actions'
import {
  chatKinds,
  type ChatError,
  type ChatRoom,
  type ChatMention,
  type ChatMessage,
} from '~/lib/chat-history'

const props = defineProps<{
  room: ChatRoom
  connected: boolean
  attachment?: ChatAttachment
  retryFile?: File
  mentions: ChatMention[]
  actor: string
  messages: ChatMessage[]
  more: boolean
  loading: boolean
  failure?: ChatError
  action?: ChatAction
  notice: string
  reply?: ChatMessage
  pinsAvailable: boolean
  anchor?: string
}>()
const draft = defineModel<string>('draft', { required: true })
defineEmits<{
  options: [id: string]
  mention: []
  settings: []
  close: []
  upload: [file: File]
  remove: []
  context: [id?: string]
  refresh: []
  older: []
  reply: [id?: string]
  act: [action: ChatAction, id?: string]
}>()
const showPicker = ref(false)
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
          {{ chatKinds[room.kind] }}{{ connected ? '' : ' · Live-Verbindung ausstehend'
          }}{{ room.archived ? ' · Archiv' : '' }}
        </p>
      </div>

      <Button
        v-if="anchor === undefined"
        variant="ghost"
        size="icon"
        aria-label="Gesprächsdetails"
        :disabled="!!action || !!failure || loading"
        @click="$emit('settings')"
        ><Settings2 aria-hidden="true"
      /></Button>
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
    <div v-if="anchor === undefined" class="flex flex-wrap gap-1 border-b px-3 py-1">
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
        v-if="room.kind === 'dm' || room.kind === 'topic'"
        size="sm"
        variant="ghost"
        :disabled="loading || !!action || !!failure"
        @click="$emit('act', 'archive')"
      >
        <component :is="room.archived ? ArchiveRestore : Archive" aria-hidden="true" />
        {{ room.archived ? 'Aus Archiv holen' : 'Archivieren' }}
      </Button>
      <Button
        v-if="pinsAvailable"
        size="icon"
        variant="ghost"
        :disabled="loading || !!action || !!failure"
        aria-label="Gespräch anpinnen"
        :aria-pressed="room.pinned"
        :title="room.pinned ? 'Lösen' : 'Anpinnen'"
        @click="$emit('act', 'pin')"
      >
        <component :is="room.pinned ? PinOff : Pin" aria-hidden="true" />
      </Button>
      <Button
        size="icon"
        variant="ghost"
        :disabled="loading || !!action || !!failure"
        aria-label="Gespräch stummschalten"
        :aria-pressed="room.muted"
        :title="room.muted ? 'Ton aktivieren' : 'Stummschalten'"
        @click="$emit('act', 'mute')"
      >
        <component :is="room.muted ? Bell : BellOff" aria-hidden="true" />
      </Button>
    </div>
    <div v-else class="flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2 text-sm">
      Verlinkte Nachricht
      <Button variant="outline" size="sm" :disabled="!!action" @click="$emit('context')"
        >Zum aktuellen Verlauf</Button
      >
    </div>
    <div
      ref="viewport"
      tabindex="0"
      aria-label="Nachrichtenverlauf"
      class="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted/30 p-4"
    >
      <AsyncState v-if="failure" :state="failure" @retry="$emit('refresh')" />
      <AsyncState v-else-if="loading && !messages.length" state="loading" />
      <AsyncState
        v-else-if="!messages.length"
        state="empty"
        :message="
          anchor === undefined ? 'Noch keine Nachrichten.' : 'Verlinkte Nachricht ist nicht verfügbar.'
        "
      />
      <template v-else>
        <div v-if="more" class="mb-4 flex justify-center">
          <Button size="sm" variant="outline" :disabled="loading || !!action" @click="$emit('older')">{{
            loading ? 'Wird geladen …' : 'Ältere Nachrichten'
          }}</Button>
        </div>
        <ol class="space-y-3">
          <ChatMessageRow
            v-for="message in messages"
            :key="message.id"
            :message="message"
            :mine="message.sender_id === actor"
            :busy="!!action || loading"
            :anchor="anchor"
            @context="$emit('context', $event)"
            @options="$emit('options', $event)"
            @download="$emit('act', 'download', $event)"
            @reply="$emit('reply', $event)"
          />
        </ol>
      </template>
    </div>
    <p v-if="notice" role="status" class="px-3 py-2 text-sm text-muted-foreground">{{ notice }}</p>
    <form v-if="anchor === undefined" class="space-y-2 border-t p-3" @submit.prevent="$emit('act', 'send')">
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
      <div v-if="attachment" class="flex items-center justify-between gap-2 rounded-md bg-muted px-2 text-sm">
        <span class="truncate">{{ attachment.name }}</span><Button
          variant="ghost"
          size="icon"
          aria-label="Anhang entfernen"
          :disabled="!!action"
          @click="$emit('remove')"
          ><X aria-hidden="true"
        /></Button>
      </div>
      <FilePicker
        v-else-if="showPicker"
        :accept="acceptedFiles"
        label="Datei als Anhang hochladen"
        :disabled="!!action || !!failure || loading"
        @select="$emit('upload', $event)"
      />
      <Button
        v-if="retryFile && !attachment"
        variant="outline"
        size="sm"
        :disabled="loading || !!action || !!failure"
        class="max-w-full"
        @click="$emit('upload', retryFile)"
        ><span class="truncate">{{ retryFile.name }} erneut hochladen</span></Button
      >
      <p v-if="mentions.length" class="truncate text-sm">
        {{ mentions.map((m) => '@' + m.display_name).join(' ') }}
      </p>
      <div class="flex items-end gap-1">
        <Button
          variant="ghost"
          size="icon"
          aria-label="Personen markieren"
          :disabled="!!action || !!failure || loading"
          @click="$emit('mention')"
          ><AtSign aria-hidden="true"
        /></Button>
        <Button
          v-if="!attachment"
          size="icon"
          variant="ghost"
          aria-label="Datei anhängen"
          :aria-pressed="showPicker"
          :disabled="!!action || !!failure"
          @click="showPicker = !showPicker"
          ><Paperclip aria-hidden="true"
        /></Button>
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
          :disabled="!!action || !!failure || (!draft.trim() && !attachment) || loading"
        >
          <Send aria-hidden="true" />
        </Button>
      </div>
    </form>
  </section>
</template>
