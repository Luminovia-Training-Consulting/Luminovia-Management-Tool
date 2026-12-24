<script setup lang="ts">
import {
  Archive,
  CheckSquare,
  GraduationCap,
  Mail,
  MessageSquarePlus,
  RefreshCw,
  RotateCcw,
  UsersRound,
} from 'lucide-vue-next'
import { computed, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatRoomRow from '~/components/molecules/ChatRoomRow.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import type { ChatRoomKindFilter } from '~/composables/chat/useChatFilters'
import type { ChatError, ChatRoom } from '~/lib/chat-history'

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
const sortedVisible = computed(() => {
  const lounge = props.visible.filter((room) => room.kind === 'general')
  if (!lounge.length) return props.visible
  return [...lounge, ...props.visible.filter((room) => room.kind !== 'general')]
})
const pickedRooms = computed(() => props.rooms.filter((room) => picked.value.includes(room.id)))
const archivablePicked = computed(() =>
  picked.value.filter((roomId) => {
    const item = props.rooms.find((room) => room.id === roomId)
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
  picked.value = picked.value.includes(roomId)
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
    ? (props.rooms.find((item) => item.id === pending.value[0])?.title ?? 'Chat')
    : pending.value.length + ' Chats'
}
</script>

<template>
  <section
    aria-label="Gespräche"
    class="min-h-0 min-w-0 flex-1 flex-col border-e border-hairline/80 lg:flex lg:w-80 lg:max-w-sm lg:flex-none xl:w-96"
    :class="hasSelected && !contactsOpen ? 'hidden' : 'flex'"
  >
    <slot v-if="contactsOpen" name="contacts" />
    <template v-else>
      <header class="space-y-3 border-b border-hairline/80 surface-hero tone-blue p-4">
        <div class="flex items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-2">
            <h2 class="truncate font-display text-lg font-semibold tracking-tight">Unterhaltungen</h2>
            <Badge variant="tone" class="tabular-nums">{{ filteredCount }}</Badge>
          </div>
          <div class="flex shrink-0 items-center gap-1.5">
            <Button
              variant="outline"
              size="icon-sm"
              shape="pill"
              :aria-pressed="selecting"
              aria-label="Chats auswählen"
              title="Chats auswählen"
              @click="selecting ? stopSelecting() : (selecting = true)"
              ><CheckSquare aria-hidden="true"
            /></Button>
            <Button
              variant="tinted"
              size="icon-sm"
              shape="pill"
              aria-label="Neue Direktnachricht"
              title="Neue Direktnachricht"
              :disabled="actionBusy"
              @click="$emit('open-contacts')"
              ><MessageSquarePlus aria-hidden="true"
            /></Button>
            <Button
              variant="outline"
              size="icon-sm"
              shape="pill"
              aria-label="Gespräche aktualisieren"
              title="Gespräche aktualisieren"
              :disabled="directoryLoading || actionBusy"
              @click="$emit('refresh')"
              ><RefreshCw aria-hidden="true"
            /></Button>
          </div>
        </div>
        <div
          v-if="loungeAvailable"
          class="space-y-1.5 rounded-2xl border p-2.5 surface-tone tone-blue shadow-2xs"
          :class="loungeActive ? 'border-primary/50 ring-1 ring-primary/35' : 'border-tone/35'"
        >
          <div class="flex items-center justify-between gap-2 px-1">
            <span class="text-[0.6875rem] font-semibold tracking-[0.1em] text-tone uppercase">
              Angehefteter Teamraum
            </span>
            <Badge variant="tone" class="px-2 py-0.5 text-[0.625rem]">Team</Badge>
          </div>
          <Button
            :variant="loungeActive ? 'default' : 'tinted'"
            shape="pill"
            class="w-full justify-start font-semibold"
            :disabled="actionBusy"
            :aria-pressed="loungeActive"
            @click="$emit('open-lounge')"
          >
            <GraduationCap aria-hidden="true" /> Dozierenden-Lounge
          </Button>
        </div>
        <Button
          variant="tinted"
          shape="pill"
          class="w-full justify-start"
          aria-label="Gruppen und Einladungen"
          title="Gruppen & Einladungen"
          @click="$emit('open-directory')"
        >
          <UsersRound aria-hidden="true" /> Gruppen &amp; Einladungen
        </Button>
        <div v-if="selecting" class="grid gap-2" role="status">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-sm">{{ picked.length }} ausgewählt</span>
            <div class="flex flex-wrap gap-1.5">
              <Button
                size="sm"
                variant="outline"
                shape="pill"
                :disabled="!sortedVisible.length || actionBusy"
                @click="selectAllVisible"
                >Alle auswählen</Button
              >
              <Button
                v-if="picked.length"
                size="sm"
                variant="ghost"
                shape="pill"
                :disabled="actionBusy"
                @click="clearPicked"
                >Auswahl leeren</Button
              >
            </div>
          </div>
          <div class="flex flex-wrap gap-1.5">
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="!unreadPicked.length || actionBusy"
              @click="applyMarkRead"
              >Als gelesen markieren</Button
            >
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="!readPicked.length || actionBusy"
              @click="applyMarkUnread"
              >Als ungelesen</Button
            >
            <Button
              v-if="pinnablePicked.length"
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="actionBusy"
              @click="applyPin(true)"
              >Anpinnen</Button
            >
            <Button
              v-if="unpinnablePicked.length"
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="actionBusy"
              @click="applyPin(false)"
              >Lösen</Button
            >
            <Button
              v-if="mutablePicked.length"
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="actionBusy"
              @click="applyMute(true)"
              >Stummschalten</Button
            >
            <Button
              v-if="unmutablePicked.length"
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="actionBusy"
              @click="applyMute(false)"
              >Ton an</Button
            >
            <Button
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="!archivablePicked.length || actionBusy"
              @click="applyArchive"
              >{{ archive ? 'Aus Archiv holen' : 'Archivieren' }}</Button
            >
            <Button
              size="sm"
              variant="destructive"
              shape="pill"
              :disabled="!picked.length || actionBusy"
              @click="pending = picked"
              >Für mich löschen</Button
            >
          </div>
        </div>
        <SearchField v-model="search" label="Chats durchsuchen" placeholder="Name oder Chat suchen" />
        <div class="flex flex-wrap gap-1.5" role="group" aria-label="Raumart filtern">
          <Button
            v-for="pill in roomKindPills"
            :key="pill.value"
            type="button"
            size="sm"
            shape="pill"
            :variant="roomKind === pill.value ? 'default' : 'outline'"
            :aria-pressed="roomKind === pill.value"
            @click="roomKind = pill.value"
          >
            {{ pill.label }}
          </Button>
        </div>
        <div class="flex flex-wrap gap-1.5">
          <Button
            size="sm"
            shape="pill"
            :variant="unread ? 'default' : 'outline'"
            :aria-pressed="unread"
            @click="unread = !unread"
          >
            <Mail aria-hidden="true" /> Ungelesen
          </Button>
          <Button
            size="sm"
            shape="pill"
            :variant="archive ? 'default' : 'outline'"
            :aria-pressed="archive"
            @click="archive = !archive"
          >
            <Archive aria-hidden="true" /> Archiv
          </Button>
          <Button
            size="sm"
            shape="pill"
            :variant="showFilters ? 'default' : 'outline'"
            :aria-expanded="showFilters"
            @click="$emit('toggle-filters')"
            >Filter</Button
          >
          <Button
            v-if="hasActiveFilters"
            size="sm"
            shape="pill"
            variant="ghost"
            @click="$emit('reset-filters')"
          >
            <RotateCcw aria-hidden="true" />Zurücksetzen
          </Button>
        </div>
        <div v-if="showFilters" class="grid gap-1">
          <Select v-model="category" aria-label="Gespräche nach Kategorie filtern">
            <option value="">Alle Kategorien</option>
            <option v-for="(label, kind) in categories" :key="kind" :value="kind">{{ label }}</option>
          </Select>
          <Select v-if="category" v-model="filterKey" aria-label="Gespräche eingrenzen">
            <option value="">Alle Einträge</option>
            <option v-for="[key, label] in choices" :key="key" :value="key">{{ label }}</option>
          </Select>
        </div>
        <p
          v-if="(showFilters || search.trim()) && rooms.length && !facetsLoaded"
          class="text-xs text-muted-foreground"
          role="status"
        >
          <template v-if="facetStatus === 'loading'">Filter werden geladen.</template>
          <template v-else
            >Zusatzfilter nicht verfügbar.
            <Button variant="link" @click="$emit('retry-filters')">Erneut versuchen</Button></template
          >
        </p>
        <p v-if="!pinsAvailable && rooms.length" role="status" class="text-xs text-muted-foreground">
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
              :checked="picked.includes(room.id)"
              :busy="actionBusy"
              @select="$emit('select', $event)"
              @toggle="toggle"
              @remove="pending = [$event]"
            />
          </li>
        </ul>
        <InfiniteSentinel
          v-if="visible.length < filteredCount && !directoryLoading && !directoryError"
          @visible="emit('load-more')"
        />
        <AsyncState
          v-if="selectedId && !hasSelected && !directoryError && !directoryLoading"
          state="denied"
          message="Dieses Gespräch ist nicht verfügbar."
        />
      </div>
    </template>
    <Dialog
      :open="pending.length > 0"
      title="Chat für mich löschen?"
      :description="pendingTitle() + ' wird nur für dich entfernt. Andere Teilnehmende behalten den Chat.'"
      @update:open="!$event && (pending = [])"
    >
      <template #footer>
        <div class="flex justify-end gap-2">
          <Button variant="outline" @click="pending = []">Abbrechen</Button>
          <Button variant="destructive" @click="confirm">Chat für mich löschen</Button>
        </div>
      </template>
    </Dialog>
  </section>
</template>
