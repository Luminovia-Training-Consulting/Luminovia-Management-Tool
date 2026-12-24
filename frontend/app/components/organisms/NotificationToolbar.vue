<script setup lang="ts">
import { Download, RefreshCw } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import type { Inbox } from '~/lib/notifications'
import type { NotificationAction } from '~/lib/notification-actions'

defineProps<{
  inbox?: Inbox
  zone: string
  unreadOnly: boolean
  busy: boolean
  loadedCount: number
  unreadLoadedCount: number
  selectedCount: number
  allLoadedSelected: boolean
}>()

const query = defineModel<string>('query', { required: true })
const confirm = defineModel<boolean>('confirm', { required: true })

const emit = defineEmits<{
  refresh: []
  toggleUnread: []
  selectAll: []
  selectUnread: []
  clearSelection: []
  bulkMark: [read: boolean]
  exportCsv: []
  exportJson: []
  action: [value: NotificationAction]
}>()
</script>
<template>
  <div class="space-y-4 border-b border-hairline/80 surface-hero tone-peach p-3.5 sm:p-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <div class="space-y-1">
        <h2 class="font-display text-2xl font-semibold tracking-tight">Benachrichtigungen</h2>
        <p v-if="inbox" role="status" class="text-sm text-muted-foreground tabular-nums">
          {{ inbox.unread_count }} ungelesen · {{ zone }}
          <span v-if="inbox.quiet_active"> · Ruhezeit aktiv, davon {{ inbox.attention_count }} dringend</span>
        </p>
      </div>
      <Button variant="tinted" shape="pill" :disabled="busy" @click="emit('refresh')"
        ><RefreshCw aria-hidden="true" />Aktualisieren</Button
      >
    </header>
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="query"
        class="min-w-0 flex-1 basis-56"
        label="Geladene Benachrichtigungen durchsuchen"
        placeholder="Geladene Nachrichten durchsuchen"
      />
      <Button
        :variant="unreadOnly ? 'tinted' : 'outline'"
        shape="pill"
        :aria-pressed="unreadOnly"
        :disabled="busy"
        @click="emit('toggleUnread')"
      >
        {{ unreadOnly ? 'Alle anzeigen' : 'Nur ungelesene' }}
      </Button>
    </div>
    <div v-if="inbox" class="flex flex-wrap gap-2">
      <Button
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="emit('action', { action: 'refresh' })"
        >Erinnerungen abrufen</Button
      >
      <Button
        v-if="loadedCount && !allLoadedSelected"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="emit('selectAll')"
        >Alle geladenen auswählen</Button
      >
      <Button
        v-if="unreadLoadedCount"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="emit('selectUnread')"
        >Ungelesene auswählen ({{ unreadLoadedCount }})</Button
      >
      <template v-if="loadedCount">
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="emit('exportCsv')">
          <Download class="size-3.5" aria-hidden="true" />
          {{ selectedCount ? `Auswahl als CSV (${selectedCount})` : 'CSV exportieren' }}
        </Button>
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="emit('exportJson')">
          <Download class="size-3.5" aria-hidden="true" />
          {{ selectedCount ? `Auswahl als JSON (${selectedCount})` : 'JSON exportieren' }}
        </Button>
      </template>
      <template v-if="selectedCount">
        <Button size="sm" shape="pill" :disabled="busy" @click="emit('bulkMark', true)"
          >Auswahl als gelesen ({{ selectedCount }})</Button
        >
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="emit('bulkMark', false)"
          >Auswahl als ungelesen ({{ selectedCount }})</Button
        >
        <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="emit('clearSelection')"
          >Auswahl leeren</Button
        >
      </template>
      <Button
        v-if="inbox.unread_count && !confirm"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="confirm = true"
        >Alle als gelesen markieren</Button
      >
      <template v-if="confirm"
        ><Button size="sm" shape="pill" :disabled="busy" @click="emit('action', { action: 'read-all' })"
          >Alle {{ inbox.unread_count }} bestätigen</Button
        ><Button size="sm" shape="pill" :disabled="busy" variant="ghost" @click="confirm = false"
          >Abbrechen</Button
        ></template
      >
    </div>
  </div>
</template>
