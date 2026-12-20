<script setup lang="ts">
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { Archive, Mail, MessageSquare, RefreshCw } from 'lucide-vue-next'
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatRoomRow from '~/components/molecules/ChatRoomRow.vue'
import ChatConversation from '~/components/organisms/ChatConversation.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  chatError,
  chatPage,
  chatRequest,
  chatRooms,
  filterRooms,
  historySize,
  type ChatError,
  type ChatMessage,
  type ChatRoom,
} from '~/lib/chat-history'

import {
  archiveRequest,
  messageReceipt,
  readRequest,
  textRequest,
  type ChatAction,
  type ChatRetry,
} from '~/lib/chat-actions'
import { downloadDocument } from '~/lib/document-download'
const config = useRuntimeConfig().public
const client = usePortal()
const { authenticated, session, permissions } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
const scope = computed(() => JSON.stringify([actor.value, permissions.value]))
const selectedId = computed(() =>
  typeof route.query.room === 'string' ? route.query.room.toLowerCase() : '',
)
const rooms = shallowRef<ChatRoom[]>([])
const selected = computed(() => rooms.value.find((room) => room.id === selectedId.value))
const search = ref('')
const archive = ref(false)
const unread = ref(false)
const limit = ref(50)
const filtered = computed(() => filterRooms(rooms.value, search.value, archive.value, unread.value))
const visible = computed(() => filtered.value.slice(0, limit.value))
const directoryLoading = ref(false)
const directoryError = ref<ChatError>()
const archiveError = ref(false)
const messages = shallowRef<ChatMessage[]>([])
const loading = ref(false)
const failure = ref<ChatError>()
const more = ref(false)
let directory: AbortController | undefined
let history: AbortController | undefined
let checkedAt = 0

const draft = ref('')
const replyId = ref<string>()
const reply = computed(() => messages.value.find((item) => item.id === replyId.value && !item.deleted_at))
const action = ref<ChatAction>()
const notice = ref('')
let retry: ChatRetry | undefined
let pending: AbortController | undefined

function resetActions() {
  pending?.abort()
  action.value = undefined
  replyId.value = retry = undefined
  notice.value = draft.value = ''
}

async function act(type: ChatAction, messageId?: string) {
  const room = selected.value
  const owner = session.value
  if (!client || !owner || !room || !authenticated.value || action.value) return
  pending = new AbortController()
  const { signal } = pending
  action.value = type
  notice.value = ''
  try {
    if (type === 'download') {
      const file = messages.value.find((item) => item.id === messageId && !item.deleted_at)?.document_id
      if (!file) throw new Error('CHAT_FILE_MISSING')
      notice.value = 'Anhang wird geladen …'
      await downloadDocument({ client, session: owner, config, documentId: file, roomId: room.id, signal })
      if (!signal.aborted) notice.value = ''
      return
    }
    if (type === 'send' && replyId.value && !reply.value) {
      notice.value =
        'Die ursprüngliche Nachricht ist nicht mehr verfügbar. Wähle eine neue Antwort oder sende erneut ohne Bezug.'
      replyId.value = undefined
      return
    }
    const send = type === 'send' ? textRequest(room.id, draft.value, reply.value, retry) : undefined
    if (send) retry = send.retry
    const request =
      send ?? (type === 'archive' ? archiveRequest(room) : readRequest(room, messages.value.at(-1)))
    const { data, error } = await client
      .rpc(request.name, request.args)
      .setHeader('Authorization', 'Bearer ' + owner.access_token)
      .abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    if (type === 'send') {
      messageReceipt(data)
      draft.value = ''
      replyId.value = retry = undefined
    }
    await refresh()
  } catch (error) {
    if (signal.aborted) return
    notice.value =
      chatError(error) === 'denied'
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

watch([scope, selectedId], resetActions, { flush: 'sync' })

function select(room?: string) {
  const query = { ...route.query }
  if (room) query.room = room
  else delete query.room
  void router.replace({ query })
}

function clearHistory() {
  history?.abort()
  messages.value = []
  more.value = false
  loading.value = false
  failure.value = undefined
}

async function loadHistory(older = false) {
  const room = selected.value
  if (!room || !client || !actor.value) return
  if (!older) clearHistory()
  history?.abort()
  history = new AbortController()
  const { signal } = history
  loading.value = true
  const before = messages.value[0]
  try {
    const { data, error } = await client
      .rpc('chat_history_page', chatRequest(room.id, before))
      .abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    const page = chatPage(data, room.id, before)
    const existing = new Set(messages.value.map((item) => item.id))
    if (page.some((item) => existing.has(item.id))) throw new Error('CHAT_HISTORY_DUPLICATE')
    more.value = page.length === historySize
    messages.value = [...page.reverse(), ...messages.value]
  } catch (error) {
    if (signal.aborted) return
    messages.value = []
    failure.value = chatError(error)
    if (failure.value === 'denied') rooms.value = rooms.value.filter((item) => item.id !== room.id)
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

async function refresh() {
  directory?.abort()
  directory = new AbortController()
  const { signal } = directory
  directoryLoading.value = true
  directoryError.value = undefined
  checkedAt = Date.now()
  try {
    if (!client || !actor.value) throw new Error('CHAT_UNAVAILABLE')
    const [list, archives] = await Promise.all([
      client.rpc('chat_rooms_with_manual_unread').abortSignal(signal),
      client.rpc('chat_personal_archives').abortSignal(signal),
    ])
    if (signal.aborted) return
    if (list.error) throw list.error
    archiveError.value = !!archives.error
    if (archiveError.value) archive.value = false
    rooms.value = chatRooms(list.data, archives.error ? [] : archives.data)
  } catch (error) {
    if (signal.aborted) return
    rooms.value = []
    directoryError.value = chatError(error)
  } finally {
    if (!signal.aborted) directoryLoading.value = false
  }
}

watch(
  scope,
  () => {
    rooms.value = []
    search.value = ''
    unread.value = archive.value = archiveError.value = false
    clearHistory()
    if (actor.value) void refresh()
    else directory?.abort()
  },
  { immediate: true, flush: 'sync' },
)

watch(
  selected,
  (room) => {
    clearHistory()
    if (!room) resetActions()
    if (room) {
      archive.value = room.archived
      void loadHistory()
    }
  },
  { flush: 'sync' },
)
watch([search, archive, unread], () => {
  limit.value = 50
})

function focus() {
  if (!action.value && actor.value && Date.now() - checkedAt > 30_000 && !directoryLoading.value)
    void refresh()
}
onMounted(() => window.addEventListener('focus', focus))
onScopeDispose(() => {
  resetActions()
  window.removeEventListener('focus', focus)
  directory?.abort()
  history?.abort()
})
</script>

<template>
  <Card class="flex h-[calc(100dvh-10rem)] min-h-96 min-w-0 overflow-hidden p-0">
    <section
      aria-label="Gespräche"
      class="min-h-0 min-w-0 flex-1 flex-col border-e lg:flex lg:max-w-sm"
      :class="selected ? 'hidden' : 'flex'"
    >
      <header class="space-y-3 border-b p-3">
        <div class="flex items-center justify-between gap-2">
          <h2 class="font-semibold">Gespräche ({{ filtered.length }})</h2>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Gespräche aktualisieren"
            :disabled="directoryLoading"
            @click="refresh"
            ><RefreshCw aria-hidden="true"
          /></Button>
        </div>
        <SearchField v-model="search" label="Chats durchsuchen" placeholder="Name oder Chat suchen" />
        <div class="flex flex-wrap gap-2">
          <Button
            size="sm"
            :variant="unread ? 'default' : 'outline'"
            :aria-pressed="unread"
            @click="unread = !unread"
          >
            <Mail aria-hidden="true" /> Ungelesen
          </Button>
          <Button
            size="sm"
            :variant="archive ? 'default' : 'outline'"
            :aria-pressed="archive"
            :disabled="archiveError"
            @click="archive = !archive"
          >
            <Archive aria-hidden="true" /> Archiv
          </Button>
        </div>
        <p v-if="archiveError" role="status" class="text-xs text-muted-foreground">
          Archivfilter nicht verfügbar. Alle freigegebenen Chats werden angezeigt.
        </p>
      </header>
      <div class="min-h-0 flex-1 overflow-y-auto">
        <AsyncState v-if="directoryError" :state="directoryError" @retry="refresh" />
        <AsyncState v-else-if="directoryLoading && !rooms.length" state="loading" />
        <AsyncState v-else-if="!visible.length" state="empty" message="Keine passenden Gespräche." />
        <ul v-else class="divide-y">
          <li v-for="room in visible" :key="room.id">
            <ChatRoomRow :room="room" :selected="selectedId === room.id" @select="select" />
          </li>
        </ul>
        <div v-if="visible.length < filtered.length" class="flex justify-center p-3">
          <Button size="sm" variant="outline" @click="limit += 50">Weitere Gespräche</Button>
        </div>
        <AsyncState
          v-if="selectedId && !selected && !directoryError && !directoryLoading"
          state="denied"
          message="Dieses Gespräch ist nicht verfügbar."
        />
      </div>
    </section>
    <ChatConversation
      v-if="selected && actor"
      v-model:draft="draft"
      :room="selected"
      :notice="notice"
      :archive-available="!archiveError"
      :action="action"
      :reply="reply"
      @reply="replyId = $event"
      @act="act"
      :actor="actor"
      :messages="messages"
      :loading="loading"
      :failure="failure"
      :more="more"
      @close="select()"
      @older="loadHistory(true)"
      @refresh="refresh"
    />
    <div
      v-else
      class="hidden flex-1 flex-col items-center justify-center gap-3 p-6 text-center text-muted-foreground lg:flex"
    >
      <MessageSquare aria-hidden="true" />
      <p>Wähle ein Gespräch aus.</p>
    </div>
  </Card>
</template>
