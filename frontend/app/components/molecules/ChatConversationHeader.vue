<script setup lang="ts">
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
  searchOpen?: boolean
}>()

defineEmits<{
  close: []
  settings: []
  refresh: []
  context: []
  'toggle-search': []
  'open-archive': []
  act: [action: ChatAction]
}>()

const kindBadge: Record<string, { label: string; color: 'primary' | 'success' | 'warning' }> = {
  general: { label: 'Teamraum', color: 'warning' },
  lecturer_course: { label: 'Intern · Dozierende', color: 'primary' },
  participant_course: { label: 'Kurs · Teilnehmende', color: 'success' },
}
</script>

<template>
  <header
    class="flex flex-wrap items-center gap-x-1.5 gap-y-1 border-b border-hairline/80 bg-surface/80 px-2.5 py-2 sm:gap-2 sm:p-3"
  >
    <UButton
      color="neutral"
      variant="ghost"
      size="sm"
      square
      icon="i-lucide-arrow-left"
      class="rounded-full lg:hidden"
      aria-label="Zurück zur Chatliste"
      @click="$emit('close')"
    />
    <div class="min-w-36 flex-1 basis-0">
      <div class="flex min-w-0 flex-wrap items-center gap-1.5">
        <h2 class="truncate font-display text-sm font-semibold sm:text-base">{{ room.title }}</h2>
        <UBadge
          v-if="kindBadge[room.kind]"
          :color="kindBadge[room.kind]!.color"
          variant="subtle"
          class="shrink-0"
        >
          {{ kindBadge[room.kind]!.label }}
        </UBadge>
      </div>
      <p class="truncate text-xs text-muted-foreground">
        {{ chatKinds[room.kind] }}{{ connected ? '' : ' · Live-Verbindung ausstehend'
        }}{{ room.archived ? ' · Archiv' : '' }}
      </p>
    </div>

    <div class="flex max-w-full flex-wrap items-center justify-end gap-0.5 sm:gap-1">
      <UButton
        size="sm"
        square
        class="rounded-full"
        icon="i-lucide-search"
        :color="searchOpen ? 'primary' : 'neutral'"
        :variant="searchOpen ? 'soft' : 'ghost'"
        :aria-pressed="Boolean(searchOpen)"
        aria-label="Im Verlauf suchen"
        title="Im Verlauf suchen"
        @click="$emit('toggle-search')"
      />
      <UButton
        size="sm"
        square
        class="rounded-full"
        icon="i-lucide-folder-archive"
        color="neutral"
        variant="ghost"
        aria-label="Chat-Archive"
        title="Chat-Archive"
        @click="$emit('open-archive')"
      />
      <template v-if="anchor === undefined">
        <UButton
          size="sm"
          square
          class="rounded-full"
          color="neutral"
          variant="ghost"
          :icon="room.unread ? 'i-lucide-mail-open' : 'i-lucide-mail'"
          :disabled="loading || busy || hasFailure"
          :aria-label="room.unread ? 'Als gelesen markieren' : 'Als ungelesen markieren'"
          :title="room.unread ? 'Als gelesen markieren' : 'Als ungelesen markieren'"
          @click="$emit('act', 'read')"
        />
        <UButton
          v-if="room.kind === 'dm' || room.kind === 'topic'"
          size="sm"
          square
          class="rounded-full"
          color="neutral"
          variant="ghost"
          :icon="room.archived ? 'i-lucide-archive-restore' : 'i-lucide-archive'"
          :disabled="loading || busy || hasFailure"
          :aria-label="room.archived ? 'Aus Archiv holen' : 'Archivieren'"
          :title="room.archived ? 'Aus Archiv holen' : 'Archivieren'"
          @click="$emit('act', 'archive')"
        />
        <UButton
          v-if="pinsAvailable"
          size="sm"
          square
          class="rounded-full"
          :color="room.pinned ? 'primary' : 'neutral'"
          :variant="room.pinned ? 'soft' : 'ghost'"
          :icon="room.pinned ? 'i-lucide-pin-off' : 'i-lucide-pin'"
          :disabled="loading || busy || hasFailure"
          aria-label="Gespräch anpinnen"
          :aria-pressed="room.pinned"
          :title="room.pinned ? 'Lösen' : 'Anpinnen'"
          @click="$emit('act', 'pin')"
        />
        <UButton
          size="sm"
          square
          class="rounded-full"
          :color="room.muted ? 'primary' : 'neutral'"
          :variant="room.muted ? 'soft' : 'ghost'"
          :icon="room.muted ? 'i-lucide-bell' : 'i-lucide-bell-off'"
          :disabled="loading || busy || hasFailure"
          aria-label="Gespräch stummschalten"
          :aria-pressed="room.muted"
          :title="room.muted ? 'Ton aktivieren' : 'Stummschalten'"
          @click="$emit('act', 'mute')"
        />
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          square
          class="rounded-full"
          icon="i-lucide-settings-2"
          aria-label="Gesprächsdetails"
          :disabled="busy || hasFailure || loading"
          @click="$emit('settings')"
        />
      </template>
      <UButton
        color="neutral"
        variant="ghost"
        size="sm"
        square
        class="rounded-full"
        icon="i-lucide-refresh-cw"
        aria-label="Nachrichten aktualisieren"
        :disabled="loading || busy"
        @click="$emit('refresh')"
      />
    </div>
  </header>
  <div
    v-if="anchor !== undefined"
    class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/80 bg-surface/80 px-3 py-1.5 text-sm"
  >
    Verlinkte Nachricht
    <UButton
      color="neutral"
      variant="outline"
      size="sm"
      class="rounded-full"
      :disabled="busy"
      @click="$emit('context')"
      >Zum aktuellen Verlauf</UButton
    >
  </div>
</template>
