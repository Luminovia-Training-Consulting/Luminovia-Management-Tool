<script setup lang="ts">
import { Upload } from 'lucide-vue-next'
import { computed, inject, nextTick, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatComposer from '~/components/molecules/ChatComposer.vue'
import ChatConversationHeader from '~/components/molecules/ChatConversationHeader.vue'
import ChatMessageRow, { type StickerId } from '~/components/molecules/ChatMessageRow.vue'
import Button from '~/components/ui/Button.vue'
import { chatInlineActionsKey } from '~/composables/chat/useChatThread'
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
const emit = defineEmits<{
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

const inlineActions = inject(chatInlineActionsKey, undefined)
const viewport = ref<HTMLElement>()
const dragDepth = ref(0)
const canDropFile = computed(
  () => props.anchor === undefined && !props.attachment && !props.action && !props.loading && !props.failure,
)

function hasFiles(event: DragEvent): boolean {
  return Boolean(event.dataTransfer?.types.includes('Files'))
}
function onDragEnter(event: DragEvent) {
  if (!hasFiles(event)) return
  event.preventDefault()
  dragDepth.value++
}
function onDragOver(event: DragEvent) {
  if (!hasFiles(event)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = canDropFile.value ? 'copy' : 'none'
}
function onDragLeave(event: DragEvent) {
  if (!hasFiles(event)) return
  dragDepth.value = Math.max(0, dragDepth.value - 1)
}
function onDrop(event: DragEvent) {
  if (!hasFiles(event)) return
  event.preventDefault()
  dragDepth.value = 0
  if (!canDropFile.value) return
  const file = event.dataTransfer?.files?.[0]
  if (file) emit('upload', file)
}
function onReact(id: string, emoji: string) {
  inlineActions?.react(id, emoji)
}
function onRemoveMessage(id: string, mode: 'remove' | 'hide') {
  inlineActions?.remove(id, mode)
}
function onSticker(id: StickerId) {
  inlineActions?.sendSticker(id)
}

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
  <section
    class="relative flex min-h-0 min-w-0 flex-1 flex-col"
    :aria-label="room.title"
    @dragenter="onDragEnter"
    @dragover="onDragOver"
    @dragleave="onDragLeave"
    @drop="onDrop"
  >
    <div
      v-if="dragDepth > 0 && canDropFile"
      class="pointer-events-none absolute inset-2 z-20 flex flex-col items-center justify-center gap-2 rounded-2xl border-2 border-dashed border-primary bg-background/90 text-center backdrop-blur-xs"
      role="status"
    >
      <span class="grid size-12 place-items-center rounded-2xl bg-primary/15 text-primary">
        <Upload class="size-6" aria-hidden="true" />
      </span>
      <p class="font-display text-sm font-semibold text-foreground">Datei hier ablegen, um sie anzuhängen</p>
      <p class="text-xs text-muted-foreground">Sie wird sicher geprüft und im Gespräch geteilt.</p>
    </div>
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
            @react="onReact"
            @remove="onRemoveMessage"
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
      @sticker="onSticker"
    />
  </section>
</template>
