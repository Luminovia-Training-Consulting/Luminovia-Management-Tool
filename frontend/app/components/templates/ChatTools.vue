<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import ChatGroupDirectory from '~/components/organisms/ChatGroupDirectory.vue'
import ChatMentionsEditor from '~/components/organisms/ChatMentionsEditor.vue'
import ChatMessageActions from '~/components/organisms/ChatMessageActions.vue'
import Dialog from '~/components/ui/Dialog.vue'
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
  <Dialog
    v-if="props.mode === 'directory'"
    open
    :title="title[props.mode]"
    class="w-[min(42rem,calc(100%-2rem))]"
    @update:open="!busy && emit('close')"
  >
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
      <p v-if="error" role="alert" class="mt-4 text-destructive">{{ error }}</p>
    </template>
  </Dialog>
  <PanelDrawer v-else open :title="title[props.mode]" @update:open="!busy && emit('close')">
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
      <p v-if="error" role="alert" class="mt-4 text-destructive">{{ error }}</p>
    </template>
  </PanelDrawer>
</template>
