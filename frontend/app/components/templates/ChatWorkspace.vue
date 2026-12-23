<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { MessageSquare } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatDirectoryPane from '~/components/organisms/ChatDirectoryPane.vue'
import ChatThreadPane from '~/components/templates/ChatThreadPane.vue'
const ChatContactsPanel = defineAsyncComponent(() => import('~/components/templates/ChatContactsPanel.vue'))
const ChatTools = defineAsyncComponent(() => import('~/components/templates/ChatTools.vue'))
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import EmptyState from '~/components/ui/EmptyState.vue'
import { useChatFilters } from '~/composables/chat/useChatFilters'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { readRequest } from '~/lib/chat-actions'
import {
  chatError,
  chatPage,
  chatTime,
  type ChatError,
  type ChatMessage,
  type ChatRoom,
} from '~/lib/chat-history'
import { clearRooms, loungeAccess, openLounge, type ChatRpc } from '~/lib/chat-management'
import { sessionRequest } from '~/lib/order-request'
import { chatDirectory, executeChat, readConversation } from '~/lib/chat-portal'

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
const {
  search,
  archive,
  unread,
  limit,
  showFilters,
  category,
  filterKey,
  facets,
  facetStatus,
  retryFilters,
  categories,
  choices,
  filtered,
  visible,
  toggleFilters,
  resetFilters,
} = useChatFilters(rooms, scope)
const directoryLoading = ref(false)
const directoryError = ref<ChatError>()
const pinsAvailable = ref(false)
const refreshVersion = ref(0)
const threadBusy = ref(false)
const lounge = ref(false)
const removing = ref(false)
const notice = ref('')
const directoryToolOpen = ref(false)
const contactsOpen = ref(false)
const contactTarget = computed(() =>
  route.query.contact === undefined
    ? undefined
    : typeof route.query.contact === 'string'
      ? route.query.contact.toLowerCase()
      : '',
)
const threadSearch = ref('')
const searchResults = shallowRef<ChatMessage[]>([])
const searchLoading = ref(false)
const searchError = ref<ChatError>()
const searchedTerm = ref('')
const searchRetry = ref(0)
let directory: AbortController | undefined
let searchController: AbortController | undefined
let autoReadController: AbortController | undefined
let lastAutoRead = ''
let checkedAt = 0

async function changed(room?: string, leave = false) {
  directoryToolOpen.value = false
  const origin = selectedId.value
  if (leave && origin) {
    rooms.value = rooms.value.map((item) => (item.id === origin ? { ...item, personal_deleted: true } : item))
    select()
  } else if (leave) {
    select()
  }
  await refresh()
  if (room && origin === selectedId.value && rooms.value.some((item) => item.id === room)) select(room)
}
function select(room?: string, message?: string) {
  contactsOpen.value = false
  const query = { ...route.query }
  delete query.contact
  if (room && message) query.message = message
  else delete query.message
  if (room) query.room = room
  else delete query.room
  void router.replace({ query })
}
function contactStarted(room: string) {
  select(room)
  void refresh()
}
function removeRoom(roomId: string) {
  rooms.value = rooms.value.filter((item) => item.id !== roomId)
}
function revokeRoom(roomId: string) {
  directory?.abort()
  removeRoom(roomId)
  void refresh()
}

function rpcFor(signal: AbortSignal): ChatRpc | undefined {
  const owner = session.value
  if (!client || !owner) return undefined
  return (name, args = {}) => sessionRequest(client, owner, name, args, signal)
}
async function enterLounge() {
  const run = rpcFor(new AbortController().signal)
  if (!run || removing.value) return
  removing.value = true
  notice.value = ''
  try {
    const target = await openLounge(run, rooms.value)
    if (!rooms.value.some((item) => item.id === target)) await refresh()
    select(target)
  } catch {
    notice.value = 'Die Dozierenden-Lounge konnte nicht geöffnet werden.'
  } finally {
    removing.value = false
  }
}
async function removeMany(ids: string[]) {
  const run = rpcFor(new AbortController().signal)
  if (!run || removing.value) return
  removing.value = true
  notice.value = ''
  try {
    const failed = await clearRooms(run, rooms.value, ids)
    if (ids.includes(selectedId.value) && !failed.includes(selectedId.value)) select()
    rooms.value = rooms.value.map((item) =>
      ids.includes(item.id) && !failed.includes(item.id) ? { ...item, personal_deleted: true } : item,
    )
    if (failed.length) notice.value = failed.length + ' Chat(s) konnten nicht entfernt werden.'
    void refresh()
  } catch {
    notice.value = 'Chats konnten nicht entfernt werden.'
  } finally {
    removing.value = false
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
    if (facets.value) retryFilters.value++
    rooms.value = result.rooms
    const run = rpcFor(signal)
    lounge.value =
      result.rooms.some((item) => item.kind === 'general') ||
      (!!run && (await loungeAccess(run, actor.value).catch(() => false)))
    if (previous && previous.id === selected.value?.id) {
      if (previous.archived !== selected.value.archived) archive.value = selected.value.archived
      refreshVersion.value++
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
  [scope, contactTarget, selectedId],
  () => {
    contactsOpen.value = contactTarget.value !== undefined && !!actor.value
  },
  { immediate: true, flush: 'sync' },
)
watch(
  scope,
  () => {
    rooms.value = []
    directoryToolOpen.value = false
    pinsAvailable.value = false
    resetFilters()
    if (actor.value) void refresh()
    else directory?.abort()
  },
  { immediate: true, flush: 'sync' },
)
watch(
  () => selected.value?.id,
  (room) => {
    threadSearch.value = ''
    searchResults.value = []
    searchError.value = undefined
    searchedTerm.value = ''
    if (room) archive.value = selected.value?.archived ?? false
  },
  { flush: 'sync' },
)
watch(
  [() => selected.value?.id, () => selected.value?.unread_count, anchor, actor],
  ([roomId, unreadCount, messageAnchor, userId]) => {
    autoReadController?.abort()
    const room = selected.value
    if (
      !roomId ||
      !room ||
      !userId ||
      !client ||
      !session.value ||
      messageAnchor !== undefined ||
      room.personal_deleted ||
      !unreadCount ||
      unreadCount <= 0
    )
      return
    const signature = `${room.id}:${unreadCount}:${room.last_message_at ?? ''}`
    if (signature === lastAutoRead) return
    lastAutoRead = signature
    const controller = new AbortController()
    autoReadController = controller
    const owner = session.value
    void (async () => {
      try {
        const page = await readConversation({ client, session: owner, signal: controller.signal }, room.id)
        const latest = page[0]
        if (controller.signal.aborted || !latest) return
        await executeChat({ client, session: owner, signal: controller.signal }, readRequest(room, latest))
        if (controller.signal.aborted) return
        rooms.value = rooms.value.map((item) =>
          item.id === room.id ? { ...item, unread_count: 0, manual_unread: false, unread: false } : item,
        )
      } catch {
        // Best-effort UX; manual read/unread controls remain available.
      }
    })()
  },
  { immediate: true },
)
watch(
  [() => selected.value?.id, threadSearch, actor, searchRetry],
  ([roomId, rawTerm, userId], _, onCleanup) => {
    searchController?.abort()
    searchError.value = undefined
    const term = rawTerm.trim()
    if (!roomId || !userId || !client || !session.value || !term) {
      searchLoading.value = false
      searchResults.value = []
      searchedTerm.value = ''
      return
    }
    searchLoading.value = true
    const owner = session.value
    const timer = setTimeout(() => {
      const controller = new AbortController()
      searchController = controller
      void (async () => {
        try {
          const data = await sessionRequest(
            client,
            owner,
            'chat_history_page',
            { p_room_id: roomId, p_before_at: null, p_before_id: null, p_search: term },
            controller.signal,
          )
          if (controller.signal.aborted) return
          searchResults.value = chatPage(data, roomId).filter((item) => !item.deleted_at)
          searchedTerm.value = term
        } catch (error) {
          if (!controller.signal.aborted) {
            searchResults.value = []
            searchedTerm.value = term
            searchError.value = chatError(error)
          }
        } finally {
          if (!controller.signal.aborted) searchLoading.value = false
        }
      })()
    }, 300)
    onCleanup(() => {
      clearTimeout(timer)
      searchController?.abort()
    })
  },
)
watch([anchor], () => (directoryToolOpen.value = false))

function focus() {
  if (!threadBusy.value && actor.value && Date.now() - checkedAt > 30_000 && !directoryLoading.value)
    void refresh()
}
onMounted(() => window.addEventListener('focus', focus))
onScopeDispose(() => {
  window.removeEventListener('focus', focus)
  directory?.abort()
  searchController?.abort()
  autoReadController?.abort()
})
</script>

<template>
  <Card accent="blue" class="flex h-[calc(100dvh-10rem)] min-h-96 min-w-0 overflow-hidden rounded-2xl p-0">
    <ChatDirectoryPane
      v-model:search="search"
      v-model:unread="unread"
      v-model:archive="archive"
      v-model:category="category"
      v-model:filter-key="filterKey"
      :contacts-open="contactsOpen"
      :rooms="rooms"
      :filtered-count="filtered.length"
      :visible="visible"
      :selected-id="selectedId"
      :has-selected="!!selected"
      :directory-loading="directoryLoading"
      :directory-error="directoryError"
      :action-busy="threadBusy || removing"
      :pins-available="pinsAvailable"
      :categories="categories"
      :choices="choices"
      :facets-loaded="!!facets"
      :facet-status="facetStatus"
      :show-filters="showFilters"
      :lounge-available="lounge"
      :lounge-active="selected?.kind === 'general'"
      @open-directory="directoryToolOpen = true"
      @open-contacts="contactsOpen = true"
      @open-lounge="enterLounge"
      @remove="removeMany"
      @refresh="refresh"
      @toggle-filters="toggleFilters"
      @retry-filters="retryFilters++"
      @select="select"
      @load-more="limit += 50"
    >
      <template #contacts>
        <ChatContactsPanel
          v-if="actor"
          :actor="actor"
          :scope="scope"
          :target="contactTarget"
          @started="contactStarted"
          @close="contactTarget === undefined ? (contactsOpen = false) : select(selectedId, anchor)"
        />
      </template>
    </ChatDirectoryPane>
    <div
      v-if="selected && actor"
      class="flex min-h-0 min-w-0 flex-1 flex-col"
      :class="contactsOpen ? 'hidden lg:flex' : ''"
    >
      <div class="flex flex-wrap items-center gap-2 border-b border-hairline/80 bg-card px-3 py-2">
        <SearchField
          v-model="threadSearch"
          class="min-w-44 flex-1"
          label="Nachrichten im Gespräch durchsuchen"
          placeholder="Im Verlauf suchen"
        />
        <Button v-if="threadSearch.trim()" size="sm" variant="ghost" @click="threadSearch = ''"
          >Suche leeren</Button
        >
      </div>
      <div
        v-if="threadSearch.trim()"
        class="max-h-48 overflow-y-auto border-b border-hairline/80 bg-surface-muted/40 p-2 text-sm"
        aria-label="Suchtreffer im Gespräch"
      >
        <AsyncState v-if="searchLoading" state="loading" />
        <AsyncState v-else-if="searchError" :state="searchError" @retry="searchRetry++" />
        <p v-else-if="!searchResults.length" class="px-2 py-1 text-xs text-muted-foreground" role="status">
          Keine Treffer für „{{ searchedTerm }}“.
        </p>
        <ul v-else class="divide-y divide-hairline/80">
          <li v-for="hit in searchResults" :key="hit.id" class="py-1">
            <Button
              variant="ghost"
              size="sm"
              class="h-auto w-full justify-start gap-2 px-2 py-1.5 text-left whitespace-normal"
              @click="select(selected.id, hit.id)"
            >
              <span class="grid min-w-0 flex-1 gap-0.5">
                <span class="text-xs font-semibold text-muted-foreground"
                  >{{ hit.sender_name }} · {{ chatTime(hit.created_at) }}</span
                >
                <span class="line-clamp-2 font-normal wrap-anywhere">{{ hit.body || 'Anhang' }}</span>
              </span>
            </Button>
          </li>
        </ul>
      </div>
      <ChatThreadPane
        :actor="actor"
        :scope="scope"
        :room="selected"
        :anchor="anchor"
        :pins-available="pinsAvailable"
        :order="rooms.filter((r) => r.pinned).map((r) => r.id)"
        :refresh-version="refreshVersion"
        :hidden-on-mobile="contactsOpen"
        @context="select(selected.id, $event)"
        @close="select()"
        @refresh="refresh"
        @busy="threadBusy = $event"
        @denied="removeRoom"
        @revoke="revokeRoom"
        @changed="changed"
      />
    </div>
    <div v-else class="hidden flex-1 items-center justify-center p-6 lg:flex">
      <EmptyState
        :icon="MessageSquare"
        title="Kein Gespräch ausgewählt"
        message="Wähle ein Gespräch aus."
        class="border-0 bg-transparent"
      />
    </div>
  </Card>
  <p v-if="notice" role="alert" class="mt-2 text-sm text-destructive">{{ notice }}</p>
  <ChatTools
    v-if="directoryToolOpen && actor"
    :actor="actor"
    mode="directory"
    :room="selected"
    :order="rooms.filter((r) => r.pinned).map((r) => r.id)"
    :mentions="[]"
    :connected="false"
    @close="directoryToolOpen = false"
    @done="changed"
  />
</template>
