<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatComposer from '~/components/molecules/ChatComposer.vue'
import ChatConversationHeader from '~/components/molecules/ChatConversationHeader.vue'
import ChatMessageRow, {
  formatChatBodyPreview,
  type StickerId,
} from '~/components/molecules/ChatMessageRow.vue'
import { chatInlineActionsKey } from '~/composables/chat/useChatThread'
import type { ChatAction, ChatAttachment } from '~/lib/chat-actions'
import {
  chatTime,
  type ChatError,
  type ChatMention,
  type ChatMessage,
  type ChatRoom,
} from '~/lib/chat-history'
import { canEdit } from '~/lib/chat-management'

const EDIT_WINDOW_MS = 900_000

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
  searchOpen?: boolean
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
  'toggle-search': []
  'open-archive': []
  act: [action: ChatAction, id?: string]
}>()

const inlineActions = inject(chatInlineActionsKey, undefined)
const pinnedMessages = computed(() => inlineActions?.pinnedMessages.value ?? [])
const pinnedExpanded = ref(false)
const viewport = ref<HTMLElement>()
const dragDepth = ref(0)
const now = ref(Date.now())
let editWindowTimer: ReturnType<typeof setInterval> | undefined
let lastRoomId = props.room.id
let lastScrolledAnchor: string | undefined

onMounted(() => {
  editWindowTimer = setInterval(() => {
    const current = Date.now()
    const hasCandidate = props.messages.some(
      (item) =>
        !item.deleted_at &&
        item.sender_id === props.actor &&
        Boolean(item.content_version) &&
        current - Date.parse(item.created_at) < EDIT_WINDOW_MS + 60_000,
    )
    if (hasCandidate || current - now.value >= EDIT_WINDOW_MS) {
      now.value = current
    }
  }, 15_000)
})

onBeforeUnmount(() => {
  if (editWindowTimer !== undefined) {
    clearInterval(editWindowTimer)
    editWindowTimer = undefined
  }
})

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
async function onSaveEdit(id: string, body: string): Promise<boolean> {
  if (!inlineActions) return false
  return inlineActions.edit(id, body)
}

watch(
  () => props.room.id,
  () => {
    pinnedExpanded.value = false
  },
)

// Track oldest/newest message IDs to distinguish prepend, append, anchor jump, and in-place edits/reactions.
watch(
  [() => props.messages, () => props.anchor, () => props.room.id],
  async ([current, anchor, roomId], [previous, prevAnchor]) => {
    const roomChanged = roomId !== lastRoomId
    if (roomChanged) {
      lastRoomId = roomId
      lastScrolledAnchor = undefined
    }
    if (anchor === undefined) lastScrolledAnchor = undefined
    const box = viewport.value
    if (!box || !current.length) return
    const prevFirstId = previous?.[0]?.id
    const prevLastId = previous?.at(-1)?.id
    const currFirstId = current[0]?.id
    const currLast = current.at(-1)
    const currLastId = currLast?.id
    const isInitial = !previous?.length || roomChanged
    const isPrepend =
      !isInitial &&
      prevFirstId !== currFirstId &&
      prevLastId === currLastId &&
      current.length > previous.length
    const isNewAppend =
      !isInitial &&
      currLastId !== undefined &&
      currLastId !== prevLastId &&
      !previous.some((item) => item.id === currLastId)
    const anchorChanged = anchor !== undefined && anchor !== prevAnchor
    const distanceFromBottom = box.scrollHeight - box.clientHeight - box.scrollTop
    const isNearBottom = distanceFromBottom <= 120
    const appendedByMe = isNewAppend && currLast?.sender_id === props.actor
    const scrollFromBottom = box.scrollHeight - box.scrollTop
    await nextTick()
    if (viewport.value !== box) return
    if (anchor !== undefined && (isInitial || anchorChanged || lastScrolledAnchor !== anchor)) {
      const target = box.querySelector<HTMLElement>('[aria-current="true"]')
      if (target) {
        lastScrolledAnchor = anchor
        target.scrollIntoView({ block: 'center' })
        return
      }
    }
    if (isPrepend) {
      box.scrollTop = Math.max(0, box.scrollHeight - scrollFromBottom)
    } else if (isInitial || (isNewAppend && (isNearBottom || appendedByMe))) {
      box.scrollTop = box.scrollHeight
    }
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
      class="pointer-events-none absolute inset-2 z-20 flex flex-col items-center justify-center gap-2 rounded-2xl border-2 border-dashed border-primary bg-default/90 text-center backdrop-blur-xs"
      role="status"
    >
      <span class="grid size-12 place-items-center rounded-2xl bg-primary/15 text-primary">
        <UIcon name="i-lucide-upload" class="size-6" aria-hidden="true" />
      </span>
      <p class="font-display text-sm font-semibold text-default">Datei hier ablegen, um sie anzuhängen</p>
      <p class="text-xs text-muted">Sie wird sicher geprüft und im Gespräch geteilt.</p>
    </div>
    <ChatConversationHeader
      :room="room"
      :connected="connected"
      :loading="loading"
      :has-failure="!!failure"
      :busy="!!action"
      :pins-available="pinsAvailable"
      :anchor="anchor"
      :search-open="searchOpen"
      @close="$emit('close')"
      @settings="$emit('settings')"
      @refresh="$emit('refresh')"
      @context="$emit('context')"
      @toggle-search="$emit('toggle-search')"
      @open-archive="$emit('open-archive')"
      @act="$emit('act', $event)"
    />
    <slot name="search" />
    <div
      v-if="pinnedMessages.length"
      role="region"
      aria-label="Angeheftete Nachrichten"
      class="border-b border-hairline/80 bg-accented/25 px-3 py-1.5 text-xs"
    >
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-pin" class="size-3.5 shrink-0 text-primary" aria-hidden="true" />
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          class="h-auto min-h-11 min-w-0 flex-1 justify-start px-1 py-0.5 text-left text-xs font-normal lg:min-h-0"
          @click="$emit('context', pinnedMessages[0]!.id)"
        >
          <span class="truncate">
            <strong>{{ pinnedMessages[0]!.sender_name }}:</strong>
            {{ formatChatBodyPreview(pinnedMessages[0]!.body) }}
          </span>
        </UButton>
        <UButton
          v-if="pinnedMessages.length > 1"
          color="neutral"
          variant="ghost"
          size="sm"
          class="min-h-11 shrink-0 rounded-full px-2 text-xs lg:h-6 lg:min-h-0"
          :aria-expanded="pinnedExpanded"
          @click="pinnedExpanded = !pinnedExpanded"
        >
          {{ pinnedExpanded ? 'Weniger' : `+${pinnedMessages.length - 1}` }}
        </UButton>
      </div>
      <UCollapsible v-if="pinnedMessages.length > 1" v-model:open="pinnedExpanded">
        <template #content>
          <ul class="mt-1 space-y-1 border-t border-hairline/60 pt-1">
            <li v-for="pin in pinnedMessages.slice(1)" :key="pin.id">
              <UButton
                color="neutral"
                variant="ghost"
                size="sm"
                class="h-auto min-h-11 w-full justify-start px-1 py-0.5 text-left text-xs font-normal lg:min-h-0"
                @click="$emit('context', pin.id)"
              >
                <span class="truncate">
                  <strong>{{ pin.sender_name }}</strong> · {{ chatTime(pin.created_at) }} ·
                  {{ formatChatBodyPreview(pin.body) }}
                </span>
              </UButton>
            </li>
          </ul>
        </template>
      </UCollapsible>
    </div>
    <div
      ref="viewport"
      tabindex="0"
      aria-label="Nachrichtenverlauf"
      class="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-surface-muted/40 p-3 sm:p-4"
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
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="loading || !!action"
            @click="$emit('older')"
            >{{ loading ? 'Wird geladen …' : 'Ältere Nachrichten' }}</UButton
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
            :editable="canEdit(message, actor, now)"
            :on-save-edit="onSaveEdit"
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
    <p v-if="notice" role="status" class="px-3 py-2 text-sm text-muted">{{ notice }}</p>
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
