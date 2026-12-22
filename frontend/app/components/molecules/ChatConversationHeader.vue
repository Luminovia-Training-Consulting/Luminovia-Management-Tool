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
  <header class="flex items-center gap-2 border-b border-hairline/80 bg-surface/80 p-3">
    <Button
      variant="ghost"
      size="icon"
      shape="pill"
      aria-label="Zurück zur Chatliste"
      @click="$emit('close')"
    >
      <ArrowLeft aria-hidden="true" />
    </Button>
    <div class="min-w-0 flex-1">
      <h2 class="truncate font-display text-base font-semibold">{{ room.title }}</h2>
      <p class="truncate text-xs text-muted-foreground">
        {{ chatKinds[room.kind] }}{{ connected ? '' : ' · Live-Verbindung ausstehend'
        }}{{ room.archived ? ' · Archiv' : '' }}
      </p>
    </div>

    <Button
      v-if="anchor === undefined"
      variant="ghost"
      size="icon"
      shape="pill"
      aria-label="Gesprächsdetails"
      :disabled="busy || hasFailure || loading"
      @click="$emit('settings')"
      ><Settings2 aria-hidden="true"
    /></Button>
    <Button
      variant="ghost"
      size="icon"
      shape="pill"
      aria-label="Nachrichten aktualisieren"
      :disabled="loading || busy"
      @click="$emit('refresh')"
    >
      <RefreshCw aria-hidden="true" />
    </Button>
  </header>
  <div
    v-if="anchor === undefined"
    class="flex flex-wrap gap-1.5 border-b border-hairline/80 bg-surface/80 px-3 py-1.5"
  >
    <Button
      size="sm"
      shape="pill"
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
      shape="pill"
      variant="ghost"
      :disabled="loading || busy || hasFailure"
      @click="$emit('act', 'archive')"
    >
      <component :is="room.archived ? ArchiveRestore : Archive" aria-hidden="true" />
      {{ room.archived ? 'Aus Archiv holen' : 'Archivieren' }}
    </Button>
    <Button
      v-if="pinsAvailable"
      size="icon-sm"
      shape="pill"
      :variant="room.pinned ? 'tinted' : 'ghost'"
      :disabled="loading || busy || hasFailure"
      aria-label="Gespräch anpinnen"
      :aria-pressed="room.pinned"
      :title="room.pinned ? 'Lösen' : 'Anpinnen'"
      @click="$emit('act', 'pin')"
    >
      <component :is="room.pinned ? PinOff : Pin" aria-hidden="true" />
    </Button>
    <Button
      size="icon-sm"
      shape="pill"
      :variant="room.muted ? 'tinted' : 'ghost'"
      :disabled="loading || busy || hasFailure"
      aria-label="Gespräch stummschalten"
      :aria-pressed="room.muted"
      :title="room.muted ? 'Ton aktivieren' : 'Stummschalten'"
      @click="$emit('act', 'mute')"
    >
      <component :is="room.muted ? Bell : BellOff" aria-hidden="true" />
    </Button>
  </div>
  <div
    v-else
    class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/80 bg-surface/80 px-3 py-2 text-sm"
  >
    Verlinkte Nachricht
    <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="$emit('context')"
      >Zum aktuellen Verlauf</Button
    >
  </div>
</template>
