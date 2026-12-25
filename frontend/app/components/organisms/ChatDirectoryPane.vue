<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatRoomRow from '~/components/molecules/ChatRoomRow.vue'
import type { ChatRoomKindFilter } from '~/composables/chat/useChatFilters'
import type { ChatError, ChatRoom } from '~/lib/chat-history'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  contactsOpen: boolean
  rooms: ChatRoom[]
  filteredCount: number
  visible: ChatRoom[]
  selectedId: string
  hasSelected: boolean
  directoryLoading: boolean
  directoryError?: ChatError
  actionBusy: boolean
  pinsAvailable: boolean
  categories: Record<string, string>
  choices: [string, string][]
  facetsLoaded: boolean
  facetStatus: string
  showFilters: boolean
  hasActiveFilters?: boolean
  loungeAvailable: boolean
  loungeActive: boolean
}>()

const search = defineModel<string>('search', { required: true })
const unread = defineModel<boolean>('unread', { required: true })
const archive = defineModel<boolean>('archive', { required: true })
const roomKind = defineModel<ChatRoomKindFilter>('roomKind', { default: 'all' })
const category = defineModel<string>('category', { required: true })
const filterKey = defineModel<string>('filterKey', { required: true })

const emit = defineEmits<{
  'open-directory': []
  'open-lounge': []
  remove: [ids: string[]]
  'archive-many': [ids: string[], archived: boolean]
  'mark-read-many': [ids: string[]]
  'mark-unread-many': [ids: string[]]
  'pin-many': [ids: string[], pinned: boolean]
  'mute-many': [ids: string[], muted: boolean]
  'open-contacts': []
  refresh: []
  'toggle-filters': []
  'retry-filters': []
  'reset-filters': []
  select: [roomId: string]
  'load-more': []
}>()

const roomKindPills: { value: ChatRoomKindFilter; label: string }[] = [
  { value: 'all', label: 'Alle' },
  { value: 'dm', label: 'Direkt' },
  { value: 'group', label: 'Gruppen' },
  { value: 'course', label: 'Kurse' },
]

const selecting = ref(false)
const picked = shallowRef<string[]>([])
const pending = shallowRef<string[]>([])
const hasLoungeRoom = computed(() =>
  props.rooms.some((room) => room.kind === 'general' && !room.personal_deleted),
)
const sortedVisible = computed(() => {
  const lounge = props.visible.filter((room) => room.kind === 'general')
  if (!lounge.length) return props.visible
  return [...lounge, ...props.visible.filter((room) => room.kind !== 'general')]
})
const roomById = computed(() => {
  const map = new Map<string, ChatRoom>()
  for (const room of props.rooms) map.set(room.id, room)
  return map
})
const pickedSet = computed(() => new Set(picked.value))
const pickedRooms = computed(() => props.rooms.filter((room) => pickedSet.value.has(room.id)))
const archivablePicked = computed(() =>
  picked.value.filter((roomId) => {
    const item = roomById.value.get(roomId)
    return item && (item.kind === 'dm' || item.kind === 'topic') && item.archived !== !archive.value
  }),
)
const unreadPicked = computed(() => pickedRooms.value.filter((room) => room.unread).map((room) => room.id))
const readPicked = computed(() => pickedRooms.value.filter((room) => !room.unread).map((room) => room.id))
const pinnablePicked = computed(() => pickedRooms.value.filter((room) => !room.pinned).map((room) => room.id))
const unpinnablePicked = computed(() =>
  pickedRooms.value.filter((room) => room.pinned).map((room) => room.id),
)
const mutablePicked = computed(() => pickedRooms.value.filter((room) => !room.muted).map((room) => room.id))
const unmutablePicked = computed(() => pickedRooms.value.filter((room) => room.muted).map((room) => room.id))
function toggle(roomId: string) {
  picked.value = pickedSet.value.has(roomId)
    ? picked.value.filter((key) => key !== roomId)
    : [...picked.value, roomId]
}
function selectAllVisible() {
  picked.value = sortedVisible.value.map((room) => room.id)
}
function clearPicked() {
  picked.value = []
}
function stopSelecting() {
  selecting.value = false
  picked.value = []
}
function applyArchive() {
  const ids = archivablePicked.value
  if (!ids.length) return
  const target = !archive.value
  stopSelecting()
  emit('archive-many', ids, target)
}
function applyMarkRead() {
  const ids = unreadPicked.value
  if (!ids.length) return
  stopSelecting()
  emit('mark-read-many', ids)
}
function applyMarkUnread() {
  const ids = readPicked.value
  if (!ids.length) return
  stopSelecting()
  emit('mark-unread-many', ids)
}
function applyPin(pinned: boolean) {
  const ids = pinned ? pinnablePicked.value : unpinnablePicked.value
  if (!ids.length) return
  stopSelecting()
  emit('pin-many', ids, pinned)
}
function applyMute(muted: boolean) {
  const ids = muted ? mutablePicked.value : unmutablePicked.value
  if (!ids.length) return
  stopSelecting()
  emit('mute-many', ids, muted)
}
watch([search, archive, roomKind, unread, category, filterKey], () => {
  if (selecting.value && picked.value.length) picked.value = []
})
function confirm() {
  const ids = pending.value
  pending.value = []
  stopSelecting()
  if (ids.length) emit('remove', ids)
}
function pendingTitle() {
  return pending.value.length === 1
    ? (roomById.value.get(pending.value[0] ?? '')?.title ?? 'Chat')
    : pending.value.length + ' Chats'
}
const categoryItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle Kategorien', ''),
  ...Object.entries(props.categories).map(([kind, label]) => selectItem(label, kind)),
])
const choiceItems = computed<PortalSelectItem[]>(() => [
  selectItem('Alle Einträge', ''),
  ...props.choices.map(([key, label]) => selectItem(label, key)),
])
</script>

<template>
  <section
    aria-label="Gespräche"
    class="min-h-0 min-w-0 flex-1 flex-col border-e border-hairline/80 md:flex md:w-72 md:max-w-xs md:flex-none lg:w-80 lg:max-w-sm xl:w-96"
    :class="hasSelected && !contactsOpen ? 'hidden' : 'flex'"
  >
    <slot v-if="contactsOpen" name="contacts" />
    <template v-else>
      <header class="space-y-2.5 border-b border-hairline/80 surface-hero tone-blue p-3">
        <div class="flex items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-2">
            <h2 class="truncate font-display text-base font-semibold tracking-tight">Unterhaltungen</h2>
            <UBadge
              color="primary"
              variant="subtle"
              class="bg-tone/15 text-tone ring-1 ring-inset ring-tone/30 tabular-nums"
              >{{ filteredCount }}</UBadge
            >
          </div>
          <div class="flex shrink-0 items-center gap-1">
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              square
              icon="i-lucide-square-check"
              class="size-9 min-h-9 rounded-full"
              :aria-pressed="selecting"
              aria-label="Chats auswählen"
              title="Chats auswählen"
              @click="selecting ? stopSelecting() : (selecting = true)"
            />
            <UButton
              color="primary"
              variant="soft"
              size="sm"
              square
              icon="i-lucide-message-square-plus"
              class="size-9 min-h-9 rounded-full"
              aria-label="Neue Direktnachricht"
              title="Neue Direktnachricht"
              :disabled="actionBusy"
              @click="$emit('open-contacts')"
            />
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              square
              icon="i-lucide-refresh-cw"
              class="size-9 min-h-9 rounded-full"
              aria-label="Gespräche aktualisieren"
              title="Gespräche aktualisieren"
              :disabled="directoryLoading || actionBusy"
              @click="$emit('refresh')"
            />
          </div>
        </div>
        <div class="flex flex-wrap items-center gap-1.5">
          <UButton
            v-if="loungeAvailable && !hasLoungeRoom"
            color="primary"
            :variant="loungeActive ? 'solid' : 'soft'"
            size="sm"
            icon="i-lucide-graduation-cap"
            class="flex-1 justify-start rounded-full font-semibold"
            :disabled="actionBusy"
            :aria-pressed="loungeActive"
            @click="$emit('open-lounge')"
          >
            Lounge
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-users-round"
            class="flex-1 justify-start rounded-full"
            aria-label="Gruppen und Einladungen"
            title="Gruppen & Einladungen"
            @click="$emit('open-directory')"
          >
            Gruppen &amp; Einladungen
          </UButton>
        </div>
        <div v-if="selecting" class="grid gap-2" role="status">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-sm">{{ picked.length }} ausgewählt</span>
            <div class="flex flex-wrap gap-1.5">
              <UButton
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="!sortedVisible.length || actionBusy"
                @click="selectAllVisible"
                >Alle auswählen</UButton
              >
              <UButton
                v-if="picked.length"
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                :disabled="actionBusy"
                @click="clearPicked"
                >Auswahl leeren</UButton
              >
            </div>
          </div>
          <div class="flex flex-wrap gap-1.5">
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="!unreadPicked.length || actionBusy"
              @click="applyMarkRead"
              >Als gelesen markieren</UButton
            >
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="!readPicked.length || actionBusy"
              @click="applyMarkUnread"
              >Als ungelesen</UButton
            >
            <UButton
              v-if="pinnablePicked.length"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="actionBusy"
              @click="applyPin(true)"
              >Anpinnen</UButton
            >
            <UButton
              v-if="unpinnablePicked.length"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="actionBusy"
              @click="applyPin(false)"
              >Lösen</UButton
            >
            <UButton
              v-if="mutablePicked.length"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="actionBusy"
              @click="applyMute(true)"
              >Stummschalten</UButton
            >
            <UButton
              v-if="unmutablePicked.length"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="actionBusy"
              @click="applyMute(false)"
              >Ton an</UButton
            >
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="!archivablePicked.length || actionBusy"
              @click="applyArchive"
              >{{ archive ? 'Aus Archiv holen' : 'Archivieren' }}</UButton
            >
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="!picked.length || actionBusy"
              @click="pending = picked"
              >Für mich löschen</UButton
            >
          </div>
        </div>
        <SearchField v-model="search" label="Chats durchsuchen" placeholder="Name oder Chat suchen" />
        <div class="flex flex-wrap gap-1.5" role="group" aria-label="Raumart filtern">
          <UButton
            v-for="pill in roomKindPills"
            :key="pill.value"
            type="button"
            size="sm"
            class="rounded-full"
            :color="roomKind === pill.value ? 'primary' : 'neutral'"
            :variant="roomKind === pill.value ? 'solid' : 'outline'"
            :aria-pressed="roomKind === pill.value"
            @click="roomKind = pill.value"
          >
            {{ pill.label }}
          </UButton>
        </div>
        <div class="flex flex-wrap gap-1.5">
          <UButton
            size="sm"
            icon="i-lucide-mail"
            class="rounded-full"
            :color="unread ? 'primary' : 'neutral'"
            :variant="unread ? 'solid' : 'outline'"
            :aria-pressed="unread"
            @click="unread = !unread"
          >
            Ungelesen
          </UButton>
          <UButton
            size="sm"
            icon="i-lucide-archive"
            class="rounded-full"
            :color="archive ? 'primary' : 'neutral'"
            :variant="archive ? 'solid' : 'outline'"
            :aria-pressed="archive"
            @click="archive = !archive"
          >
            Archiv
          </UButton>
          <UButton
            size="sm"
            class="rounded-full"
            :color="showFilters ? 'primary' : 'neutral'"
            :variant="showFilters ? 'solid' : 'outline'"
            :aria-expanded="showFilters"
            @click="$emit('toggle-filters')"
            >Filter</UButton
          >
          <UButton
            v-if="hasActiveFilters"
            size="sm"
            color="neutral"
            variant="ghost"
            icon="i-lucide-rotate-ccw"
            class="rounded-full"
            @click="$emit('reset-filters')"
          >
            Zurücksetzen
          </UButton>
        </div>
        <div v-if="showFilters" class="grid gap-1">
          <USelect
            :model-value="toSelectValue(category)"
            :items="categoryItems"
            value-key="value"
            label-key="label"
            class="w-full"
            aria-label="Gespräche nach Kategorie filtern"
            @update:model-value="category = fromSelectValue($event)"
          />
          <USelect
            v-if="category"
            :model-value="toSelectValue(filterKey)"
            :items="choiceItems"
            value-key="value"
            label-key="label"
            class="w-full"
            aria-label="Gespräche eingrenzen"
            @update:model-value="filterKey = fromSelectValue($event)"
          />
        </div>
        <p
          v-if="(showFilters || search.trim()) && rooms.length && !facetsLoaded"
          class="text-xs text-muted"
          role="status"
        >
          <template v-if="facetStatus === 'loading'">Filter werden geladen.</template>
          <template v-else
            >Zusatzfilter nicht verfügbar.
            <UButton color="primary" variant="link" @click="$emit('retry-filters')"
              >Erneut versuchen</UButton
            ></template
          >
        </p>
        <p v-if="!pinsAvailable && rooms.length" role="status" class="text-xs text-muted">
          Angepinnte Chats konnten nicht geladen werden.
        </p>
      </header>
      <div class="min-h-0 flex-1 overflow-y-auto">
        <AsyncState v-if="directoryError" :state="directoryError" @retry="$emit('refresh')" />
        <AsyncState v-else-if="directoryLoading && !rooms.length" state="loading" />
        <AsyncState v-else-if="!sortedVisible.length" state="empty" message="Keine passenden Gespräche." />
        <ul v-else class="divide-y divide-hairline/80">
          <li v-for="room in sortedVisible" :key="room.id">
            <ChatRoomRow
              :room="room"
              :selected="selectedId === room.id"
              :select-mode="selecting"
              :checked="pickedSet.has(room.id)"
              :busy="actionBusy"
              @select="$emit('select', $event)"
              @toggle="toggle"
              @remove="pending = [$event]"
            />
          </li>
        </ul>
        <InfiniteSentinel
          v-if="visible.length < filteredCount && !directoryLoading && !directoryError"
          :key="`${visible.length}:${filteredCount}`"
          @visible="emit('load-more')"
        />
        <AsyncState
          v-if="selectedId && !hasSelected && !directoryError && !directoryLoading"
          state="denied"
          message="Dieses Gespräch ist nicht verfügbar."
        />
      </div>
    </template>
    <UModal
      :open="pending.length > 0"
      title="Chat für mich löschen?"
      :description="pendingTitle() + ' wird nur für dich entfernt. Andere Teilnehmende behalten den Chat.'"
      @update:open="!$event && (pending = [])"
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="pending = []">Abbrechen</UButton>
          <UButton color="error" variant="solid" @click="confirm">Chat für mich löschen</UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
