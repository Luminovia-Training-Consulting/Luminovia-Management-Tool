<script setup lang="ts">
import { defineAsyncComponent, toRef } from 'vue'
import ChatConversation from '~/components/organisms/ChatConversation.vue'
const ChatTools = defineAsyncComponent(() => import('~/components/templates/ChatTools.vue'))
import { useChatThread } from '~/composables/chat/useChatThread'
import type { ChatRoom } from '~/lib/chat-history'

const props = defineProps<{
  actor: string
  scope: string
  room: ChatRoom
  anchor?: string
  pinsAvailable: boolean
  order: string[]
  refreshVersion: number
  hiddenOnMobile?: boolean
  searchOpen?: boolean
}>()

const emit = defineEmits<{
  context: [id?: string]
  close: []
  refresh: []
  busy: [active: boolean]
  denied: [roomId: string]
  revoke: [roomId: string]
  changed: [room?: string, leave?: boolean]
  'toggle-search': []
  'open-archive': []
}>()

const {
  messages,
  loading,
  failure,
  more,
  connected,
  tool,
  targetMessage,
  mentions,
  draft,
  replyId,
  reply,
  action,
  notice,
  attachment,
  retryFile,
  options,
  applyMentions,
  jump,
  changed,
  act,
  loadHistory,
} = useChatThread({
  actor: toRef(props, 'actor'),
  scope: toRef(props, 'scope'),
  room: toRef(props, 'room'),
  anchor: toRef(props, 'anchor'),
  pinsAvailable: toRef(props, 'pinsAvailable'),
  refreshVersion: toRef(props, 'refreshVersion'),
  onContext: (id) => emit('context', id),
  onRefresh: () => emit('refresh'),
  onBusy: (active) => emit('busy', active),
  onDenied: (roomId) => emit('denied', roomId),
  onRevoke: (roomId) => emit('revoke', roomId),
  onChanged: (room, leave) => emit('changed', room, leave),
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
    :search-open="searchOpen"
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
    @toggle-search="$emit('toggle-search')"
    @open-archive="$emit('open-archive')"
  >
    <template #search>
      <slot name="search" />
    </template>
  </ChatConversation>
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
