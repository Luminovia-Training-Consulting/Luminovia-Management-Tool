<script setup lang="ts">
import { Download, MoreHorizontal, RefreshCw } from 'lucide-vue-next'
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'
import type { Inbox } from '~/lib/notifications'
import type { NotificationAction } from '~/lib/notification-actions'

const props = defineProps<{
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

const moreItems = computed<MenuActionItem[]>(() => {
  const items: MenuActionItem[] = [{ key: 'reminders', label: 'Erinnerungen abrufen', disabled: props.busy }]
  if (props.loadedCount && !props.allLoadedSelected) {
    items.push({ key: 'select-all', label: 'Alle geladenen auswählen', disabled: props.busy })
  }
  if (props.unreadLoadedCount) {
    items.push({
      key: 'select-unread',
      label: `Ungelesene auswählen (${props.unreadLoadedCount})`,
      disabled: props.busy,
    })
  }
  if (props.loadedCount) {
    items.push({
      key: 'export-csv',
      label: props.selectedCount ? `Auswahl als CSV (${props.selectedCount})` : 'CSV exportieren',
      icon: Download,
      disabled: props.busy,
    })
    items.push({
      key: 'export-json',
      label: props.selectedCount ? `Auswahl als JSON (${props.selectedCount})` : 'JSON exportieren',
      icon: Download,
      disabled: props.busy,
    })
  }
  return items
})

function onMoreSelect(key: string) {
  if (key === 'reminders') emit('action', { action: 'refresh' })
  else if (key === 'select-all') emit('selectAll')
  else if (key === 'select-unread') emit('selectUnread')
  else if (key === 'export-csv') emit('exportCsv')
  else if (key === 'export-json') emit('exportJson')
}
</script>
<template>
  <div class="space-y-3 border-b border-hairline/80 surface-hero tone-peach p-3.5 sm:p-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <div class="space-y-1">
        <h2 class="font-display text-2xl font-semibold tracking-tight">Benachrichtigungen</h2>
        <p v-if="inbox" role="status" class="text-sm text-muted-foreground tabular-nums">
          {{ inbox.unread_count }} ungelesen · {{ zone }}
          <span v-if="inbox.quiet_active"> · Ruhezeit aktiv, davon {{ inbox.attention_count }} dringend</span>
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-if="inbox && inbox.unread_count && !confirm"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="confirm = true"
          >Alle gelesen</Button
        >
        <template v-if="inbox && confirm">
          <Button size="sm" shape="pill" :disabled="busy" @click="emit('action', { action: 'read-all' })"
            >Alle {{ inbox.unread_count }} bestätigen</Button
          >
          <Button size="sm" shape="pill" :disabled="busy" variant="ghost" @click="confirm = false"
            >Abbrechen</Button
          >
        </template>
        <Button variant="tinted" size="sm" shape="pill" :disabled="busy" @click="emit('refresh')"
          ><RefreshCw aria-hidden="true" />Aktualisieren</Button
        >
        <DropdownMenu v-if="inbox" :items="moreItems" align="end" @select="onMoreSelect">
          <template #trigger>
            <Button
              type="button"
              variant="outline"
              size="icon-sm"
              shape="pill"
              aria-label="Weitere Aktionen"
              title="Weitere Aktionen"
              :disabled="busy"
            >
              <MoreHorizontal aria-hidden="true" />
            </Button>
          </template>
        </DropdownMenu>
      </div>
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
    <div v-if="inbox && selectedCount" class="flex flex-wrap items-center gap-2">
      <span class="text-xs font-medium text-muted-foreground tabular-nums"
        >{{ selectedCount }} ausgewählt</span
      >
      <Button size="sm" shape="pill" :disabled="busy" @click="emit('bulkMark', true)"
        >Als gelesen ({{ selectedCount }})</Button
      >
      <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="emit('bulkMark', false)"
        >Als ungelesen ({{ selectedCount }})</Button
      >
      <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="emit('clearSelection')"
        >Auswahl leeren</Button
      >
    </div>
  </div>
</template>
