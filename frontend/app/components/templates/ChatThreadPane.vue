<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ChatConversation from '~/components/organisms/ChatConversation.vue'
import ChatTools from '~/components/templates/ChatTools.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  archiveRequest,
  messageReceipt,
  preferenceRequest,
  readRequest,
  textRequest,
  type ChatAction,
  type ChatAttachment,
  type ChatRetry,
} from '~/lib/chat-actions'
import {
  chatError,
  historySize,
  type ChatError,
  type ChatMention,
  type ChatMessage,
  type ChatRoom,
} from '~/lib/chat-history'
import type { ChatTool } from '~/lib/chat-management'
import { executeChat, readConversation } from '~/lib/chat-portal'
import { watchChat } from '~/lib/chat-realtime'
import { downloadDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'

const props = defineProps<{
  actor: string
  scope: string
  room: ChatRoom
  anchor?: string
  pinsAvailable: boolean
  order: string[]
  refreshVersion: number
  hiddenOnMobile?: boolean
}>()

const emit = defineEmits<{
  context: [id?: string]
  close: []
  refresh: []
  busy: [active: boolean]
  denied: [roomId: string]
  revoke: [roomId: string]
  changed: [room?: string, leave?: boolean]
}>()

const config = useRuntimeConfig().public
const client = usePortal()
const { authenticated, session } = usePortalAuth()

const messages = shallowRef<ChatMessage[]>([])
const loading = ref(false)
const failure = ref<ChatError>()
const more = ref(false)
const connected = ref(false)
const tool = ref<Exclude<ChatTool, 'directory'>>()
const opened = ref<string>()
const targetMessage = computed(() => messages.value.find((m) => m.id === opened.value && !m.deleted_at))
const mentions = ref<ChatMention[]>([])
const draft = ref('')
const replyId = ref<string>()
const reply = computed(() => messages.value.find((item) => item.id === replyId.value && !item.deleted_at))
const action = ref<ChatAction>()
const notice = ref('')
const attachment = shallowRef<ChatAttachment>()
const retryFile = shallowRef<File>()
let retry: ChatRetry | undefined
let uploadAttempt: { file: File; id: string } | undefined
let pending: AbortController | undefined
let history: AbortController | undefined

function options(id: string) {
  opened.value = id
  tool.value = 'message'
}
function applyMentions(value: ChatMention[]) {
  mentions.value = value
  tool.value = undefined
}
function jump(id: string) {
  tool.value = undefined
  emit('context', id)
}
function changed(room?: string, leave = false) {
  tool.value = undefined
  if (leave) {
    clearHistory()
    resetActions()
  }
  emit('changed', room, leave)
}
function clearHistory() {
  history?.abort()
  messages.value = []
  more.value = false
  loading.value = false
  failure.value = undefined
}
function resetActions() {
  tool.value = undefined
  pending?.abort()
  attachment.value = uploadAttempt = retryFile.value = undefined
  action.value = undefined
  replyId.value = retry = undefined
  mentions.value = []
  notice.value = draft.value = ''
}

async function act(type: ChatAction, messageId?: string, file?: File) {
  const room = props.room
  const owner = session.value
  if (!client || !owner || !authenticated.value || action.value || loading.value || failure.value) return
  if (props.anchor !== undefined && type !== 'download') return
  if (type === 'pin' && !props.pinsAvailable) return
  pending = new AbortController()
  const { signal } = pending
  action.value = type
  notice.value = ''
  try {
    if (type === 'upload') {
      if (!file || attachment.value) return
      retryFile.value = undefined
      if (uploadAttempt?.file !== file) uploadAttempt = { file, id: crypto.randomUUID() }
      notice.value = 'Datei wird hochgeladen und geprüft …'
      const document = await uploadDocument(
        client,
        owner,
        config,
        { scope: 'room', kind: 'chat', roomId: room.id },
        file,
        uploadAttempt.id,
        signal,
      )
      if (!signal.aborted) {
        attachment.value = { roomId: room.id, id: document.id, name: file.name }
        uploadAttempt = undefined
        notice.value = ''
      }
      return
    }
    if (type === 'download') {
      const id = messages.value.find((item) => item.id === messageId && !item.deleted_at)?.document_id
      if (!id) throw new Error('CHAT_FILE_MISSING')
      notice.value = 'Anhang wird geladen …'
      await downloadDocument({ client, session: owner, config, documentId: id, roomId: room.id, signal })
      if (!signal.aborted) notice.value = ''
      return
    }
    if (type === 'send' && replyId.value && !reply.value) {
      notice.value =
        'Die ursprüngliche Nachricht ist nicht mehr verfügbar. Wähle eine neue Antwort oder sende erneut ohne Bezug.'
      replyId.value = undefined
      return
    }
    const send =
      type === 'send'
        ? textRequest(
            room.id,
            draft.value,
            reply.value,
            retry,
            attachment.value,
            mentions.value.map((p) => p.user_id),
          )
        : undefined
    if (send) retry = send.retry
    const request =
      send ??
      (type === 'archive'
        ? archiveRequest(room)
        : type === 'pin' || type === 'mute'
          ? preferenceRequest(type, room)
          : readRequest(room, messages.value.at(-1)))
    const data = await executeChat({ client, session: owner, signal }, request)
    if (signal.aborted) return
    if (type === 'send') {
      messageReceipt(data)
      attachment.value = uploadAttempt = retryFile.value = undefined
      mentions.value = []
      draft.value = ''
      replyId.value = retry = undefined
    }
    emit('refresh')
  } catch (error) {
    if (signal.aborted) return
    if (
      type === 'upload' &&
      file &&
      !(
        error instanceof Error &&
        ['file_type', 'file_size', 'HTTP 403', 'HTTP 413', 'HTTP 415', 'session_changed'].includes(
          error.message,
        )
      )
    )
      retryFile.value = file
    else if (type === 'upload') uploadAttempt = undefined
    notice.value =
      type === 'upload'
        ? uploadFailure(error)
        : chatError(error) === 'denied'
          ? 'Keine Berechtigung für diese Aktion.'
          : type === 'download'
            ? 'Der Anhang ist nicht verfügbar oder noch nicht freigegeben.'
            : type === 'send'
              ? 'Versand nicht bestätigt. Bitte erneut versuchen.'
              : 'Änderung nicht bestätigt. Aktualisiere das Gespräch.'
  } finally {
    if (!signal.aborted) action.value = undefined
  }
}

async function loadHistory(older = false) {
  const room = props.room
  const owner = session.value
  if (!client || !props.actor || !owner) return
  failure.value = undefined
  history?.abort()
  history = new AbortController()
  const { signal } = history
  loading.value = true
  const before = older ? messages.value[0] : undefined
  try {
    const page = await readConversation({ client, session: owner, signal }, room.id, before, props.anchor)
    if (signal.aborted) return
    const retained = older ? messages.value : []
    const existing = new Set(retained.map((item) => item.id))
    if (page.some((item) => existing.has(item.id))) throw new Error('CHAT_HISTORY_DUPLICATE')
    more.value = props.anchor === undefined && page.length === historySize
    const next = [...page.reverse(), ...retained]
    if (older || JSON.stringify(next) !== JSON.stringify(messages.value)) messages.value = next
  } catch (error) {
    if (signal.aborted) return
    messages.value = []
    failure.value = chatError(error)
    if (failure.value === 'denied') emit('denied', room.id)
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(
  () => !!action.value,
  (active) => emit('busy', active),
  { immediate: true },
)
watch([() => props.anchor, failure], () => (tool.value = undefined))
watch([() => props.scope, () => props.room.id], resetActions, { flush: 'sync' })
watch(
  [() => props.room.id, () => props.anchor],
  () => {
    clearHistory()
    void loadHistory()
  },
  { immediate: true, flush: 'sync' },
)
watch(
  () => props.refreshVersion,
  () => void loadHistory(),
)
watch(
  [() => props.actor, () => props.room.id],
  ([user, roomId], _, cleanup) => {
    connected.value = false
    if (!client || !user || !roomId) return
    cleanup(
      watchChat(client, user, roomId, {
        connected: (ready) => (connected.value = ready),
        refresh: async () => {
          emit('refresh')
        },
        revoke: () => {
          clearHistory()
          resetActions()
          emit('revoke', roomId)
        },
      }),
    )
  },
  { immediate: true, flush: 'sync' },
)
onScopeDispose(() => {
  resetActions()
  history?.abort()
  emit('busy', false)
})
</script>

<template>
  <ChatConversation
    :class="hiddenOnMobile ? 'hidden lg:flex' : ''"
    :connected="connected"
    :attachment="attachment"
    :retry-file="retryFile"
    v-model:draft="draft"
    :room="room"
    :notice="notice"
    :pins-available="pinsAvailable"
    :anchor="anchor"
    :action="action"
    :reply="reply"
    :actor="actor"
    :mentions="mentions"
    :messages="messages"
    :loading="loading"
    :failure="failure"
    :more="more"
    @upload="act('upload', undefined, $event)"
    @remove="attachment = undefined"
    @context="$emit('context', $event)"
    @reply="replyId = $event"
    @act="act"
    @mention="tool = 'mentions'"
    @options="options"
    @settings="tool = 'settings'"
    @close="$emit('close')"
    @older="loadHistory(true)"
    @refresh="$emit('refresh')"
  />
  <ChatTools
    v-if="tool"
    :actor="actor"
    :mode="tool"
    :room="room"
    :order="order"
    :mentions="mentions"
    :message="targetMessage"
    :connected="connected"
    @close="tool = undefined"
    @jump="jump"
    @mention="applyMentions"
    @done="changed"
  />
</template>
