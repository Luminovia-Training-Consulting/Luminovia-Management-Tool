<script setup lang="ts">
import { ref, shallowRef, watch, computed } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { sessionRequest } from '~/lib/order-request'
import { requestKey, type Attempt } from '~/lib/request-key'
import { chatError, type ChatRoom, type ChatMessage, type ChatMention } from '~/lib/chat-history'
import {
  canEdit,
  messageCommand,
  roomCommand,
  roomDetails,
  chatCourses,
  chatGroups,
  changeGroup,
  topicPins,
  candidates,
  checkedMentions,
  quickReactions,
  type ChatRpc,
  type ChatTool,
  type RoomDetails,
  type ChatGroups,
  type RoomChange,
  type MessageChange,
  type GroupChange,
  type TopicPins,
} from '~/lib/chat-management'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatRoomSettings from '~/components/organisms/ChatRoomSettings.vue'
import ChatGroupDirectory from '~/components/organisms/ChatGroupDirectory.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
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
const client = usePortal(),
  { session, authenticated, permissions } = usePortalAuth()
const details = shallowRef<RoomDetails>(),
  groups = shallowRef<ChatGroups>()
const courses = shallowRef<Awaited<ReturnType<typeof chatCourses>>>()
function searchCourses(search: string, more = false) {
  void operate(async (run) => {
    if (!groups.value?.coursePeople) return
    const previous = more ? courses.value : undefined
    if (!more) courses.value = undefined
    const result = await chatCourses(run, search, previous)
    if (run === rpc) courses.value = result
  })
}
const pins = shallowRef<TopicPins>()
const people = shallowRef<ChatMention[]>([]),
  chosen = ref<ChatMention[]>([])
const mode = ref<'edit' | 'hide' | 'remove'>()
const body = ref(''),
  busy = ref(false),
  error = ref(''),
  retry = ref(0)
const state = ref<'loading' | 'unavailable' | 'denied'>()
let rpc: ChatRpc | undefined, attempt: Attempt | undefined
watch(
  [
    () => session.value?.access_token,
    authenticated,
    () => JSON.stringify(permissions.value),
    () => props.room?.owner_id,
    () => props.message?.content_version,
    () => props.message?.id,
    retry,
  ],
  async (_, __, cleanup) => {
    const actor = session.value
    const room = props.room
    state.value = 'loading'
    rpc = undefined
    attempt = undefined
    mode.value = undefined
    error.value = ''
    busy.value = false
    courses.value = undefined
    details.value = groups.value = pins.value = undefined
    people.value = chosen.value = []
    if (
      !client ||
      !authenticated.value ||
      !actor ||
      actor.user.id !== props.actor ||
      (!room && props.mode !== 'directory')
    ) {
      state.value = 'denied'
      return
    }
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const run: ChatRpc = (name, args = {}) => sessionRequest(client, actor, name, args, ctrl.signal)
    rpc = run
    try {
      if (props.mode === 'directory') {
        const result = await chatGroups(run, props.actor, permissions.value.includes('courses.manage'))
        if (!ctrl.signal.aborted) groups.value = result
      } else if (room) {
        if (props.mode === 'settings') {
          const result = await roomDetails(run, props.actor, room, permissions.value, props.connected)
          if (!ctrl.signal.aborted) details.value = result
        } else if (props.mode === 'mentions') {
          const result = await candidates(run, room)
          if (!ctrl.signal.aborted) {
            people.value = result
            chosen.value = result.filter((m) => props.mentions.some((p) => p.user_id === m.user_id))
          }
        } else {
          const item = props.message
          if (!item || item.deleted_at || item.room_id !== room.id) {
            state.value = 'denied'
            return
          }
          if (room.kind === 'topic' && props.connected && item.can_moderate) {
            const result = topicPins.parse(await run('chat_topic_pinned_messages', { p_room_id: room.id }))
            if (!ctrl.signal.aborted) pins.value = result
          }
        }
      }
      if (!ctrl.signal.aborted) state.value = undefined
    } catch (reason) {
      if (!ctrl.signal.aborted) state.value = chatError(reason)
    }
  },
  { immediate: true, flush: 'sync' },
)
async function operate(fn: (run: ChatRpc) => Promise<void>) {
  const run = rpc
  if (!run || busy.value || state.value) return
  busy.value = true
  error.value = ''
  try {
    await fn(run)
  } catch (reason) {
    if (run === rpc) {
      if (chatError(reason) === 'denied') state.value = 'denied'
      else error.value = 'Aktion nicht bestätigt. Bitte Eingaben und aktuellen Stand prüfen.'
    }
  } finally {
    if (run === rpc) busy.value = false
  }
}
function startEdit() {
  const room = props.room,
    item = props.message
  if (!room || !item || !canEdit(item, props.actor)) return
  void operate(async (run) => {
    const result = await candidates(run, room)
    if (run !== rpc) return
    people.value = result
    chosen.value = checkedMentions(item.mentions ?? [], result)
    body.value = item.body
    mode.value = 'edit'
  })
}
function update(change: MessageChange) {
  void operate(async (run) => {
    if (!props.room || !props.message) return
    const cmd = messageCommand(
      props.room,
      props.actor,
      props.message,
      change,
      people.value,
      props.connected ? pins.value : undefined,
    )
    attempt = requestKey(cmd, attempt)
    await run(cmd.name, change.action === 'edit' ? { ...cmd.args, p_client_id: attempt.key } : cmd.args)
    if (run === rpc) emit('done')
  })
}
function manage(change: RoomChange) {
  void operate(async (run) => {
    if (!props.room || !details.value) return
    const cmd = roomCommand(props.actor, props.room, details.value, props.order, change)
    await run(cmd.name, cmd.args)
    if (run === rpc) emit('done', undefined, change.action === 'leave' || change.action === 'clear')
  })
}
function group(change: GroupChange) {
  void operate(async (run) => {
    if (!groups.value) return
    if (change.action === 'course' && !courses.value?.items.some((item) => item.id === change.job))
      throw new Error('denied')
    const target = await changeGroup(run, groups.value, change)
    if (run === rpc) emit('done', target)
  })
}
const has = (person: ChatMention) => chosen.value.some((p) => p.user_id === person.user_id)
function toggle(person: ChatMention) {
  chosen.value = has(person)
    ? chosen.value.filter((p) => p.user_id !== person.user_id)
    : [...chosen.value, person]
}
const pinned = computed(() => pins.value?.some((m) => m.id === props.message?.id))
</script>
<template>
  <PanelDrawer open :title="title[props.mode]" @update:open="!busy && emit('close')">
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
      <ChatGroupDirectory
        v-else-if="groups"
        :data="groups"
        :busy="busy"
        :courses="courses"
        @search="searchCourses"
        @apply="group"
      />
      <div v-else-if="props.mode === 'mentions' || mode === 'edit'" class="grid gap-3">
        <label v-if="mode === 'edit'">Nachricht bearbeiten<Textarea v-model="body" maxlength="8000" /></label>
        <h3 class="font-medium">Erwähnungen · {{ chosen.length }}/20</h3>
        <p v-if="!people.length">Keine verfügbaren Personen.</p>
        <div class="flex max-h-80 flex-wrap gap-2 overflow-auto">
          <Button
            v-for="person in people"
            :key="person.user_id"
            :aria-pressed="has(person)"
            :disabled="busy || (!has(person) && chosen.length >= 20)"
            :variant="has(person) ? 'default' : 'outline'"
            class="max-w-full"
            @click="toggle(person)"
            ><span class="truncate">{{ person.display_name }}</span></Button
          >
        </div>
        <Button
          v-if="mode === 'edit' && message?.content_version"
          :disabled="busy || (!body.trim() && !message.document_id)"
          @click="update({ action: 'edit', body, people: chosen, version: message.content_version })"
          >Änderung speichern</Button
        >
        <Button v-else :disabled="busy" @click="emit('mention', checkedMentions(chosen, people))"
          >Auswahl übernehmen</Button
        >
      </div>
      <div v-else-if="message" class="grid gap-3">
        <p
          class="max-h-40 overflow-auto whitespace-pre-wrap rounded-lg bg-muted p-3 [overflow-wrap:anywhere]"
        >
          {{ message.body || 'Anhang' }}
        </p>
        <template v-if="mode === 'hide' || mode === 'remove'">
          <p>
            {{
              mode === 'hide' ? 'Diese Nachricht für dich ausblenden?' : 'Diese Nachricht für alle löschen?'
            }}
          </p>
          <Button :disabled="busy" variant="destructive" @click="update({ action: mode })">Bestätigen</Button>
          <Button :disabled="busy" variant="outline" @click="mode = undefined">Abbrechen</Button>
        </template>
        <template v-else>
          <div class="flex flex-wrap gap-1">
            <Button
              v-for="emoji in quickReactions"
              :key="emoji"
              :aria-label="'Reaktion ' + emoji"
              size="icon"
              variant="outline"
              class="aria-pressed:border-primary"
              :aria-pressed="message.reactions.some((r) => r.emoji === emoji && r.mine)"
              :disabled="busy"
              @click="update({ action: 'react', emoji })"
              >{{ emoji }}</Button
            >
          </div>
          <Button v-if="canEdit(message, actor)" variant="outline" :disabled="busy" @click="startEdit"
            >Bearbeiten</Button
          >
          <Button
            v-if="pins && connected && message.can_moderate"
            variant="outline"
            :disabled="busy"
            @click="update({ action: 'pin' })"
            >{{ pinned ? 'Anheftung lösen' : 'Für alle anheften' }}</Button
          >
          <Button variant="outline" :disabled="busy" @click="mode = 'hide'">Für mich ausblenden</Button>
          <Button
            v-if="message.can_moderate || message.sender_id === actor"
            variant="destructive"
            :disabled="busy"
            @click="mode = 'remove'"
            >Für alle löschen</Button
          >
        </template>
      </div>
      <p v-if="error" role="alert" class="mt-4 text-destructive">{{ error }}</p>
    </template>
  </PanelDrawer>
</template>
