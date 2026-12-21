<script setup lang="ts">
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { Archive, Mail, MessageSquarePlus, MessageSquare, RefreshCw } from 'lucide-vue-next'
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatRoomRow from '~/components/molecules/ChatRoomRow.vue'
import ChatContacts from '~/components/organisms/ChatContacts.vue'
import { watchChat } from '~/lib/chat-realtime'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import ChatTools from '~/components/templates/ChatTools.vue'
import type { ChatTool } from '~/lib/chat-management'
import { UsersRound } from 'lucide-vue-next'
import ChatConversation from '~/components/organisms/ChatConversation.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import {useScopedAction} from '~/composables/useScopedAction'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  chatError,
  filterRooms,chatFacets,facetIndex,
  historySize,
  type ChatError,
  type ChatMessage,
  type ChatMention,
  type ChatRoom,
} from '~/lib/chat-history'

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
  chatContacts,
  startConversation,
  type ChatContact,
  chatDirectory,
  executeChat,
  readConversation,
} from '~/lib/chat-portal'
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
const anchor = computed(() => {
  const target = route.query.message
  return target === undefined ? undefined : typeof target === 'string' ? target.toLowerCase() : ''
})
const rooms = shallowRef<ChatRoom[]>([])
const selected = computed(() => rooms.value.find((room) => room.id === selectedId.value))
const search = ref('')
const archive = ref(false)
const unread = ref(false)
const limit = ref(50)
const showFilters=ref(false),category=ref(''),filterKey=ref('')
const {data:facets,state:facetStatus,retry:retryFilters}=useScopedAction(()=>rooms.value.length&&(showFilters.value||search.value.trim()||category.value)?scope.value:undefined,async rpc=>chatFacets.parse(await rpc('chat_directory_filters',{})))
const index=computed(()=>facetIndex(rooms.value,facets.value??[]))
const categories={company:'Unternehmen',staff:'Team',course:'Kurs',lecturer:'Lehrkraft'}
const choices=computed(()=>[...new Map([...index.value.values()].flat().filter(row=>row.category===category.value).map(row=>[row.facet_key,row.label])).entries()].sort((a,b)=>a[1].localeCompare(b[1],'de')))
watch(category,()=>filterKey.value='')
function toggleFilters(){showFilters.value=!showFilters.value;if(!showFilters.value)category.value=''}
const filtered = computed(() => filterRooms(rooms.value, search.value, archive.value, unread.value,index.value,category.value,filterKey.value))
const visible = computed(() => filtered.value.slice(0, limit.value))
const directoryLoading = ref(false)
const directoryError = ref<ChatError>()
const pinsAvailable = ref(false)
const messages = shallowRef<ChatMessage[]>([])
const loading = ref(false)
const failure = ref<ChatError>()
const more = ref(false)
let directory: AbortController | undefined
let history: AbortController | undefined
let checkedAt = 0

const tool = ref<ChatTool>()
const opened = ref<string>()
const targetMessage = computed(() => messages.value.find((m) => m.id === opened.value && !m.deleted_at))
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
  select(selectedId.value, id)
}
async function changed(room?: string, leave = false) {
  tool.value = undefined
  const origin = selectedId.value
  if (leave) {
    clearHistory()
    resetActions()
    select()
  }
  await refresh()
  if (room && origin === selectedId.value && rooms.value.some((item) => item.id === room)) select(room)
}
watch([anchor, failure], () => {
  tool.value = undefined
})
const mentions = ref<ChatMention[]>([])
const draft = ref('')
const replyId = ref<string>()
const reply = computed(() => messages.value.find((item) => item.id === replyId.value && !item.deleted_at))
const action = ref<ChatAction>()
const notice = ref('')
let retry: ChatRetry | undefined
const attachment = shallowRef<ChatAttachment>()
const retryFile = shallowRef<File>()
let uploadAttempt: { file: File; id: string } | undefined
let pending: AbortController | undefined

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
  const room = selected.value
  const owner = session.value
  if (!client || !owner || !room || !authenticated.value || action.value || loading.value || failure.value)
    return
  if (anchor.value !== undefined && type !== 'download') return
  if (type === 'pin' && !pinsAvailable.value) return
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
    void refresh()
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

watch([scope, selectedId], resetActions, { flush: 'sync' })

const contactTarget = computed(() =>
  route.query.contact === undefined
    ? undefined
    : typeof route.query.contact === 'string'
      ? route.query.contact.toLowerCase()
      : '',
)
const contactsOpen = ref(false)
const contacts = shallowRef<ChatContact[]>([])
const contactsBusy = ref(false)
const contactsError = ref<ChatError>()
let contactRequest: AbortController | undefined

function hideContacts() {
  contactRequest?.abort()
  contactsOpen.value = false
  contacts.value = []
}
async function contact(id?: string) {
  const owner = session.value
  if (!owner || !client || !actor.value || (id && contactsBusy.value)) return
  contactRequest?.abort()
  contactRequest = new AbortController()
  const { signal } = contactRequest
  const ctx = { client, session: owner, signal }
  contactsOpen.value = true
  contactsBusy.value = true
  contactsError.value = undefined
  try {
    if (id) {
      const room = await startConversation(ctx, contacts.value, id)
      if (signal.aborted) return
      select(room)
      void refresh()
    } else {
      const list = await chatContacts(ctx)
      if (!signal.aborted) contacts.value = list
    }
  } catch (error) {
    if (!signal.aborted) contactsError.value = chatError(error)
  } finally {
    if (!signal.aborted) contactsBusy.value = false
  }
}
watch(
  [scope, contactTarget, selectedId],
  () => {
    hideContacts()
    if (contactTarget.value !== undefined && actor.value) void contact()
  },
  { immediate: true, flush: 'sync' },
)

function select(room?: string, message?: string) {
  hideContacts()
  const query = { ...route.query }
  delete query.contact
  if (room && message) query.message = message
  else delete query.message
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
  const owner = session.value
  if (!room || !client || !actor.value || !owner) return
  failure.value = undefined
  history?.abort()
  history = new AbortController()
  const { signal } = history
  loading.value = true
  const before = older ? messages.value[0] : undefined
  try {
    const page = await readConversation({ client, session: owner, signal }, room.id, before, anchor.value)
    if (signal.aborted) return
    const retained = older ? messages.value : []
    const existing = new Set(retained.map((item) => item.id))
    if (page.some((item) => existing.has(item.id))) throw new Error('CHAT_HISTORY_DUPLICATE')
    more.value = anchor.value === undefined && page.length === historySize
    const next = [...page.reverse(), ...retained]
    if (older || JSON.stringify(next) !== JSON.stringify(messages.value)) messages.value = next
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
    const owner = session.value
    if (!client || !owner || !actor.value) throw new Error('CHAT_UNAVAILABLE')
    const result = await chatDirectory({ client, session: owner, signal })
    if (signal.aborted) return
    pinsAvailable.value = result.pinsAvailable
    const previous = selected.value
    if(facets.value)retryFilters.value++
    rooms.value = result.rooms
    if (previous && previous.id === selected.value?.id) {
      if (previous.archived !== selected.value.archived) archive.value = selected.value.archived
      await loadHistory()
    }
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
    showFilters.value=false
    category.value=filterKey.value=''
    search.value = ''
    unread.value = archive.value = pinsAvailable.value = false
    clearHistory()
    if (actor.value) void refresh()
    else directory?.abort()
  },
  { immediate: true, flush: 'sync' },
)

watch(
  [() => selected.value?.id, anchor],
  ([room]) => {
    clearHistory()
    if (!room) resetActions()
    if (room) {
      archive.value = selected.value?.archived ?? false
      void loadHistory()
    }
  },
  { flush: 'sync' },
)
watch([search, archive, unread,category,filterKey], () => {
  limit.value = 50
})

function focus() {
  if (!action.value && actor.value && Date.now() - checkedAt > 30_000 && !directoryLoading.value)
    void refresh()
}
const connected = ref(false)
watch(
  [actor, () => selected.value?.id],
  ([user, room], _, cleanup) => {
    connected.value = false
    if (!client || !user || !room) return
    cleanup(
      watchChat(client, user, room, {
        connected(ready) {
          connected.value = ready
        },
        refresh,
        revoke() {
          directory?.abort()
          clearHistory()
          resetActions()
          rooms.value = rooms.value.filter((item) => item.id !== room)
          void refresh()
        },
      }),
    )
  },
  { immediate: true, flush: 'sync' },
)
onMounted(() => window.addEventListener('focus', focus))
onScopeDispose(() => {
  hideContacts()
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
      :class="selected && !contactsOpen ? 'hidden' : 'flex'"
    >
      <ChatContacts
        v-if="contactsOpen"
        :people="contacts"
        :target="contactTarget"
        :busy="contactsBusy"
        :failure="contactsError"
        @retry="contact()"
        @start="contact"
        @close="contactTarget === undefined ? hideContacts() : select(selectedId, anchor)"
      />
      <template v-else>
        <header class="space-y-3 border-b p-3">
          <div class="flex items-center justify-between gap-2">
            <Button
              variant="ghost"
              size="icon"
              aria-label="Gruppen und Einladungen"
              @click="tool = 'directory'"
              ><UsersRound aria-hidden="true"
            /></Button>
            <h2 class="font-semibold">Gespräche ({{ filtered.length }})</h2>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Neue Direktnachricht"
              title="Neue Direktnachricht"
              :disabled="!!action"
              @click="contact()"
              ><MessageSquarePlus aria-hidden="true"
            /></Button>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Gespräche aktualisieren"
              :disabled="directoryLoading || !!action"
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
              @click="archive = !archive"
            >
              <Archive aria-hidden="true" /> Archiv
            </Button>
            <Button size="sm" :variant="showFilters?'default':'outline'" :aria-expanded="showFilters" @click="toggleFilters">Filter</Button>
          </div>
          <div v-if="showFilters" class="grid gap-1">
          <Select v-model="category" aria-label="Gespräche nach Kategorie filtern"><option value="">Alle Kategorien</option><option v-for="(label,kind) in categories" :key="kind" :value="kind">{{label}}</option></Select>
          <Select v-if="category" v-model="filterKey" aria-label="Gespräche eingrenzen"><option value="">Alle Einträge</option><option v-for="[key,label] in choices" :key="key" :value="key">{{label}}</option></Select>
          </div>
          <p v-if="(showFilters||search.trim())&&rooms.length&&!facets" class="text-xs text-muted-foreground" role="status">
          <template v-if="facetStatus==='loading'">Filter werden geladen.</template>
          <template v-else>Zusatzfilter nicht verfügbar. <Button variant="link" @click="retryFilters++">Erneut versuchen</Button></template>
          </p>
          <p v-if="!pinsAvailable && rooms.length" role="status" class="text-xs text-muted-foreground">
            Angepinnte Chats konnten nicht geladen werden.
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
      </template>
    </section>
    <ChatConversation
      v-if="selected && actor"
      :class="contactsOpen ? 'hidden lg:flex' : ''"
      :connected="connected"
      :attachment="attachment"
      :retry-file="retryFile"
      @upload="act('upload', undefined, $event)"
      @remove="attachment = undefined"
      v-model:draft="draft"
      :room="selected"
      :notice="notice"
      :pins-available="pinsAvailable"
      :anchor="anchor"
      @context="select(selected.id, $event)"
      :action="action"
      :reply="reply"
      @reply="replyId = $event"
      @act="act"
      :actor="actor"
      @mention="tool = 'mentions'"
      @options="options"
      @settings="tool = 'settings'"
      :mentions="mentions"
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
  <ChatTools
    v-if="tool && actor"
    :actor="actor"
    :mode="tool"
    :room="selected"
    :order="rooms.filter((r) => r.pinned).map((r) => r.id)"
    :mentions="mentions"
    :message="targetMessage"
    :connected="connected"
    @close="tool = undefined"
    @jump="jump"
    @mention="applyMentions"
    @done="changed"
  />
</template>
