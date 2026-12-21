<script setup lang="ts">
import {
  Archive,
  ArchiveRestore,
  ArrowLeft,
  Bell,
  BellOff,
  Mail,
  MailOpen,
  Pin,
  PinOff,
  RefreshCw,
  Settings2,
} from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import type { ChatAction } from '~/lib/chat-actions'
import { chatKinds, type ChatRoom } from '~/lib/chat-history'

defineProps<{
  room: ChatRoom
  connected: boolean
  loading: boolean
  hasFailure: boolean
  busy: boolean
  pinsAvailable: boolean
  anchor?: string
}>()

defineEmits<{
  close: []
  settings: []
  refresh: []
  context: []
  act: [action: ChatAction]
}>()
</script>

<template>
  <header class="flex items-center gap-2 border-b p-3">
    <Button variant="ghost" size="icon" aria-label="Zurück zur Chatliste" @click="$emit('close')">
      <ArrowLeft aria-hidden="true" />
    </Button>
    <div class="min-w-0 flex-1">
      <h2 class="truncate text-base font-semibold">{{ room.title }}</h2>
      <p class="truncate text-xs text-muted-foreground">
        {{ chatKinds[room.kind] }}{{ connected ? '' : ' · Live-Verbindung ausstehend'
        }}{{ room.archived ? ' · Archiv' : '' }}
      </p>
    </div>

    <Button
      v-if="anchor === undefined"
      variant="ghost"
      size="icon"
      aria-label="Gesprächsdetails"
      :disabled="busy || hasFailure || loading"
      @click="$emit('settings')"
      ><Settings2 aria-hidden="true"
    /></Button>
    <Button
      variant="ghost"
      size="icon"
      aria-label="Nachrichten aktualisieren"
      :disabled="loading || busy"
      @click="$emit('refresh')"
    >
      <RefreshCw aria-hidden="true" />
    </Button>
  </header>
  <div v-if="anchor === undefined" class="flex flex-wrap gap-1 border-b px-3 py-1">
    <Button
      size="sm"
      variant="ghost"
      :disabled="loading || busy || hasFailure"
      @click="$emit('act', 'read')"
    >
      <component :is="room.unread ? MailOpen : Mail" aria-hidden="true" />
      {{ room.unread ? 'Als gelesen markieren' : 'Als ungelesen markieren' }}
    </Button>
    <Button
      v-if="room.kind === 'dm' || room.kind === 'topic'"
      size="sm"
      variant="ghost"
      :disabled="loading || busy || hasFailure"
      @click="$emit('act', 'archive')"
    >
      <component :is="room.archived ? ArchiveRestore : Archive" aria-hidden="true" />
      {{ room.archived ? 'Aus Archiv holen' : 'Archivieren' }}
    </Button>
    <Button
      v-if="pinsAvailable"
      size="icon"
      variant="ghost"
      :disabled="loading || busy || hasFailure"
      aria-label="Gespräch anpinnen"
      :aria-pressed="room.pinned"
      :title="room.pinned ? 'Lösen' : 'Anpinnen'"
      @click="$emit('act', 'pin')"
    >
      <component :is="room.pinned ? PinOff : Pin" aria-hidden="true" />
    </Button>
    <Button
      size="icon"
      variant="ghost"
      :disabled="loading || busy || hasFailure"
      aria-label="Gespräch stummschalten"
      :aria-pressed="room.muted"
      :title="room.muted ? 'Ton aktivieren' : 'Stummschalten'"
      @click="$emit('act', 'mute')"
    >
      <component :is="room.muted ? Bell : BellOff" aria-hidden="true" />
    </Button>
  </div>
  <div v-else class="flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2 text-sm">
    Verlinkte Nachricht
    <Button variant="outline" size="sm" :disabled="busy" @click="$emit('context')"
      >Zum aktuellen Verlauf</Button
    >
  </div>
</template>
