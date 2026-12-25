<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatGroupDirectory from '~/components/organisms/ChatGroupDirectory.vue'
import ChatMentionsEditor from '~/components/organisms/ChatMentionsEditor.vue'
import ChatMessageActions from '~/components/organisms/ChatMessageActions.vue'
import { useChatTools } from '~/composables/chat/useChatTools'
import type { ChatMention, ChatMessage, ChatRoom } from '~/lib/chat-history'
import { checkedMentions, type ChatTool } from '~/lib/chat-management'

const ChatRoomSettings = defineAsyncComponent(() => import('~/components/organisms/ChatRoomSettings.vue'))

const props = defineProps<{
  mode: ChatTool
  actor: string
  room?: ChatRoom
  order: string[]
  message?: ChatMessage
  mentions: ChatMention[]
  connected: boolean
}>()
const emit = defineEmits<{
  close: []
  done: [room?: string, leave?: boolean]
  mention: [value: ChatMention[]]
  jump: [value: string]
}>()
const title = {
  message: 'Nachrichtenaktionen',
  settings: 'Gesprächsdetails',
  mentions: 'Personen markieren',
  directory: 'Gruppen und Einladungen',
}

const {
  details,
  groups,
  courses,
  pins,
  people,
  chosen,
  mode,
  body,
  busy,
  error,
  retry,
  state,
  pinned,
  searchCourses,
  startEdit,
  update,
  manage,
  group,
  toggle,
} = useChatTools({
  mode: computed(() => props.mode),
  actor: computed(() => props.actor),
  room: computed(() => props.room),
  order: computed(() => props.order),
  message: computed(() => props.message),
  mentions: computed(() => props.mentions),
  connected: computed(() => props.connected),
  onDone: (room, leave) => emit('done', room, leave),
})
</script>

<template>
  <UModal
    v-if="props.mode === 'directory'"
    :open="true"
    :title="title[props.mode]"
    description="Kontakte durchsuchen und eine direkte Unterhaltung starten."
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[92dvh] w-[min(42rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <AsyncState v-if="state" :state="state" @retry="retry++" />
      <template v-else>
        <ChatGroupDirectory
          v-if="groups"
          :data="groups"
          :busy="busy"
          :courses="courses"
          :failed="Boolean(error)"
          @search="searchCourses"
          @apply="group"
        />
        <p v-if="error" role="alert" class="mt-4 text-error">{{ error }}</p>
      </template>
    </template>
  </UModal>
  <USlideover
    v-else
    :open="true"
    :title="title[props.mode]"
    description="Chat-Einstellungen, Benachrichtigungen und Gruppenaktionen verwalten."
    :dismissible="!busy"
    :ui="{
      content:
        'w-[min(26rem,100%)] max-w-[26rem] border-l pt-[max(1.25rem,env(safe-area-inset-top))] pb-[env(safe-area-inset-bottom)]',
      header: 'surface-hero tone-blue border-b border-hairline px-5 pb-4',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
    }"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <AsyncState v-if="state" :state="state" @retry="retry++" />
      <template v-else>
        <ChatRoomSettings
          v-if="room && details"
          :room="room"
          :actor="actor"
          :details="details"
          :order="order"
          :busy="busy"
          @apply="manage"
          @jump="emit('jump', $event)"
        />
        <ChatMentionsEditor
          v-else-if="props.mode === 'mentions' || mode === 'edit'"
          v-model:body="body"
          :editing="mode === 'edit'"
          :people="people"
          :chosen="chosen"
          :message="message"
          :busy="busy"
          @toggle="toggle"
          @save-edit="
            message?.content_version &&
            update({ action: 'edit', body, people: chosen, version: message.content_version })
          "
          @apply-mentions="emit('mention', checkedMentions(chosen, people))"
        />
        <ChatMessageActions
          v-else-if="message"
          :message="message"
          :actor="actor"
          :mode="mode"
          :pinned="pinned"
          :can-pin="Boolean(pins && message.can_moderate)"
          :busy="busy"
          @start-edit="startEdit"
          @set-mode="mode = $event"
          @update="update"
        />
        <p v-if="error" role="alert" class="mt-4 text-error">{{ error }}</p>
      </template>
    </template>
  </USlideover>
</template>
