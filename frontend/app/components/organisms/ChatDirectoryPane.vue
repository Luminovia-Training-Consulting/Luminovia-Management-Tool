<script setup lang="ts">
import { Archive, Mail, MessageSquarePlus, RefreshCw, UsersRound } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ChatRoomRow from '~/components/molecules/ChatRoomRow.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import type { ChatError, ChatRoom } from '~/lib/chat-history'

defineProps<{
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
}>()

const search = defineModel<string>('search', { required: true })
const unread = defineModel<boolean>('unread', { required: true })
const archive = defineModel<boolean>('archive', { required: true })
const category = defineModel<string>('category', { required: true })
const filterKey = defineModel<string>('filterKey', { required: true })

defineEmits<{
  'open-directory': []
  'open-contacts': []
  refresh: []
  'toggle-filters': []
  'retry-filters': []
  select: [roomId: string]
  'load-more': []
}>()
</script>

<template>
  <section
    aria-label="Gespräche"
    class="min-h-0 min-w-0 flex-1 flex-col border-e border-hairline/80 lg:flex lg:max-w-sm"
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
              variant="tinted"
              size="icon-sm"
              shape="pill"
              aria-label="Gruppen und Einladungen"
              @click="$emit('open-directory')"
              ><UsersRound aria-hidden="true"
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
              :disabled="directoryLoading || actionBusy"
              @click="$emit('refresh')"
              ><RefreshCw aria-hidden="true"
            /></Button>
          </div>
        </div>
        <SearchField v-model="search" label="Chats durchsuchen" placeholder="Name oder Chat suchen" />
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
        <AsyncState v-else-if="!visible.length" state="empty" message="Keine passenden Gespräche." />
        <ul v-else class="divide-y divide-hairline/80">
          <li v-for="room in visible" :key="room.id">
            <ChatRoomRow :room="room" :selected="selectedId === room.id" @select="$emit('select', $event)" />
          </li>
        </ul>
        <div v-if="visible.length < filteredCount" class="flex justify-center p-3">
          <Button size="sm" variant="outline" shape="pill" @click="$emit('load-more')"
            >Weitere Gespräche</Button
          >
        </div>
        <AsyncState
          v-if="selectedId && !hasSelected && !directoryError && !directoryLoading"
          state="denied"
          message="Dieses Gespräch ist nicht verfügbar."
        />
      </div>
    </template>
  </section>
</template>
