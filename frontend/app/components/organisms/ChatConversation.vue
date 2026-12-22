<script setup lang="ts">
import { nextTick, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatComposer from '~/components/molecules/ChatComposer.vue'
import ChatConversationHeader from '~/components/molecules/ChatConversationHeader.vue'
import ChatMessageRow from '~/components/molecules/ChatMessageRow.vue'
import Button from '~/components/ui/Button.vue'
import type { ChatAction, ChatAttachment } from '~/lib/chat-actions'
import type { ChatError, ChatMention, ChatMessage, ChatRoom } from '~/lib/chat-history'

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
const viewport = ref<HTMLElement>()

// Keep the same message in view when older messages are prepended.
watch(
  () => props.messages,
  async (current, previous) => {
    const box = viewport.value
    if (!box || !current.length) return
    const prepend = previous.length > 0 && current.length > previous.length
    const scrollAnchor = box.scrollHeight - box.scrollTop
    await nextTick()
    if (viewport.value === box) box.scrollTop = box.scrollHeight - (prepend ? scrollAnchor : 0)
  },
)
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-1 flex-col" :aria-label="room.title">
    <ChatConversationHeader
      :room="room"
      :connected="connected"
      :loading="loading"
      :has-failure="!!failure"
      :busy="!!action"
      :pins-available="pinsAvailable"
      :anchor="anchor"
      @close="$emit('close')"
      @settings="$emit('settings')"
      @refresh="$emit('refresh')"
      @context="$emit('context')"
      @act="$emit('act', $event)"
    />
    <div
      ref="viewport"
      tabindex="0"
      aria-label="Nachrichtenverlauf"
      class="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-surface-muted/40 p-4"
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
          <Button
            size="sm"
            variant="outline"
            shape="pill"
            :disabled="loading || !!action"
            @click="$emit('older')"
            >{{ loading ? 'Wird geladen …' : 'Ältere Nachrichten' }}</Button
          >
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
    <ChatComposer
      v-if="anchor === undefined"
      v-model:draft="draft"
      :attachment="attachment"
      :retry-file="retryFile"
      :mentions="mentions"
      :reply="reply"
      :busy="!!action"
      :loading="loading"
      :has-failure="!!failure"
      @send="$emit('act', 'send')"
      @reply="$emit('reply', $event)"
      @remove="$emit('remove')"
      @upload="$emit('upload', $event)"
      @mention="$emit('mention')"
    />
  </section>
</template>
