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
  <header
    class="flex flex-wrap items-center gap-x-1.5 gap-y-1 border-b border-hairline/80 bg-surface/80 px-2.5 py-2 sm:gap-2 sm:p-3"
  >
    <Button
      variant="ghost"
      size="icon-sm"
      shape="pill"
      aria-label="Zurück zur Chatliste"
      @click="$emit('close')"
    >
      <ArrowLeft aria-hidden="true" />
    </Button>
    <div class="min-w-36 flex-1 basis-0">
      <h2 class="truncate font-display text-sm font-semibold sm:text-base">{{ room.title }}</h2>
      <p class="truncate text-xs text-muted-foreground">
        {{ chatKinds[room.kind] }}{{ connected ? '' : ' · Live-Verbindung ausstehend'
        }}{{ room.archived ? ' · Archiv' : '' }}
      </p>
    </div>

    <div class="flex max-w-full flex-wrap items-center justify-end gap-0.5 sm:gap-1">
      <template v-if="anchor === undefined">
        <Button
          size="icon-sm"
          shape="pill"
          variant="ghost"
          :disabled="loading || busy || hasFailure"
          :aria-label="room.unread ? 'Als gelesen markieren' : 'Als ungelesen markieren'"
          :title="room.unread ? 'Als gelesen markieren' : 'Als ungelesen markieren'"
          @click="$emit('act', 'read')"
        >
          <component :is="room.unread ? MailOpen : Mail" aria-hidden="true" />
        </Button>
        <Button
          v-if="room.kind === 'dm' || room.kind === 'topic'"
          size="icon-sm"
          shape="pill"
          variant="ghost"
          :disabled="loading || busy || hasFailure"
          :aria-label="room.archived ? 'Aus Archiv holen' : 'Archivieren'"
          :title="room.archived ? 'Aus Archiv holen' : 'Archivieren'"
          @click="$emit('act', 'archive')"
        >
          <component :is="room.archived ? ArchiveRestore : Archive" aria-hidden="true" />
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
        <Button
          variant="ghost"
          size="icon-sm"
          shape="pill"
          aria-label="Gesprächsdetails"
          :disabled="busy || hasFailure || loading"
          @click="$emit('settings')"
          ><Settings2 aria-hidden="true"
        /></Button>
      </template>
      <Button
        variant="ghost"
        size="icon-sm"
        shape="pill"
        aria-label="Nachrichten aktualisieren"
        :disabled="loading || busy"
        @click="$emit('refresh')"
      >
        <RefreshCw aria-hidden="true" />
      </Button>
    </div>
  </header>
  <div
    v-if="anchor !== undefined"
    class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/80 bg-surface/80 px-3 py-1.5 text-sm"
  >
    Verlinkte Nachricht
    <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="$emit('context')"
      >Zum aktuellen Verlauf</Button
    >
  </div>
</template>
