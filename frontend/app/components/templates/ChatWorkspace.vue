<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { MessageSquare } from 'lucide-vue-next'
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ChatDirectoryPane from '~/components/organisms/ChatDirectoryPane.vue'
import ChatContactsPanel from '~/components/templates/ChatContactsPanel.vue'
import ChatThreadPane from '~/components/templates/ChatThreadPane.vue'
import ChatTools from '~/components/templates/ChatTools.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  chatError,
  chatFacets,
  facetIndex,
  filterRooms,
  type ChatError,
  type ChatRoom,
} from '~/lib/chat-history'
import { chatDirectory } from '~/lib/chat-portal'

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
const showFilters = ref(false)
const category = ref('')
const filterKey = ref('')
const {
  data: facets,
  state: facetStatus,
  retry: retryFilters,
} = useScopedAction(
  () =>
    rooms.value.length && (showFilters.value || search.value.trim() || category.value)
      ? scope.value
      : undefined,
  async (rpc) => chatFacets.parse(await rpc('chat_directory_filters', {})),
)
const index = computed(() => facetIndex(rooms.value, facets.value ?? []))
const categories = { company: 'Unternehmen', staff: 'Team', course: 'Kurs', lecturer: 'Lehrkraft' }
const choices = computed(() =>
  [
    ...new Map(
      [...index.value.values()]
        .flat()
        .filter((row) => row.category === category.value)
        .map((row) => [row.facet_key, row.label]),
    ).entries(),
  ].sort((a, b) => a[1].localeCompare(b[1], 'de')),
)
watch(category, () => (filterKey.value = ''))
function toggleFilters() {
  showFilters.value = !showFilters.value
  if (!showFilters.value) category.value = ''
}
const filtered = computed(() =>
  filterRooms(
    rooms.value,
    search.value,
    archive.value,
    unread.value,
    index.value,
    category.value,
    filterKey.value,
  ),
)
const visible = computed(() => filtered.value.slice(0, limit.value))
const directoryLoading = ref(false)
const directoryError = ref<ChatError>()
const pinsAvailable = ref(false)
const refreshVersion = ref(0)
const threadBusy = ref(false)
const directoryToolOpen = ref(false)
const contactsOpen = ref(false)
const contactTarget = computed(() =>
  route.query.contact === undefined
    ? undefined
    : typeof route.query.contact === 'string'
      ? route.query.contact.toLowerCase()
      : '',
)
let directory: AbortController | undefined
let checkedAt = 0

async function changed(room?: string, leave = false) {
  directoryToolOpen.value = false
  const origin = selectedId.value
  if (leave) select()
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
    showFilters.value = false
    directoryToolOpen.value = false
    category.value = filterKey.value = ''
    search.value = ''
    unread.value = archive.value = pinsAvailable.value = false
    if (actor.value) void refresh()
    else directory?.abort()
  },
  { immediate: true, flush: 'sync' },
)
watch(
  () => selected.value?.id,
  (room) => {
    if (room) archive.value = selected.value?.archived ?? false
  },
  { flush: 'sync' },
)
watch([anchor], () => (directoryToolOpen.value = false))
watch([search, archive, unread, category, filterKey], () => (limit.value = 50))

function focus() {
  if (!threadBusy.value && actor.value && Date.now() - checkedAt > 30_000 && !directoryLoading.value)
    void refresh()
}
onMounted(() => window.addEventListener('focus', focus))
onScopeDispose(() => {
  window.removeEventListener('focus', focus)
  directory?.abort()
})
</script>

<template>
  <Card class="flex h-[calc(100dvh-10rem)] min-h-96 min-w-0 overflow-hidden p-0">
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
      :action-busy="threadBusy"
      :pins-available="pinsAvailable"
      :categories="categories"
      :choices="choices"
      :facets-loaded="!!facets"
      :facet-status="facetStatus"
      :show-filters="showFilters"
      @open-directory="directoryToolOpen = true"
      @open-contacts="contactsOpen = true"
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
    <ChatThreadPane
      v-if="selected && actor"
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
    <div
      v-else
      class="hidden flex-1 flex-col items-center justify-center gap-3 p-6 text-center text-muted-foreground lg:flex"
    >
      <MessageSquare aria-hidden="true" />
      <p>Wähle ein Gespräch aus.</p>
    </div>
  </Card>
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
