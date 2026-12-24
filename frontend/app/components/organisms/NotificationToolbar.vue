<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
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

const moreItems = computed<DropdownMenuItem[][]>(() => {
  const items: DropdownMenuItem[] = [
    {
      label: 'Erinnerungen abrufen',
      disabled: props.busy,
      onSelect: () => emit('action', { action: 'refresh' }),
    },
  ]
  if (props.loadedCount && !props.allLoadedSelected) {
    items.push({
      label: 'Alle geladenen auswählen',
      disabled: props.busy,
      onSelect: () => emit('selectAll'),
    })
  }
  if (props.unreadLoadedCount) {
    items.push({
      label: `Ungelesene auswählen (${props.unreadLoadedCount})`,
      disabled: props.busy,
      onSelect: () => emit('selectUnread'),
    })
  }
  if (props.loadedCount) {
    items.push({
      label: props.selectedCount ? `Auswahl als CSV (${props.selectedCount})` : 'CSV exportieren',
      icon: 'i-lucide-download',
      disabled: props.busy,
      onSelect: () => emit('exportCsv'),
    })
    items.push({
      label: props.selectedCount ? `Auswahl als JSON (${props.selectedCount})` : 'JSON exportieren',
      icon: 'i-lucide-download',
      disabled: props.busy,
      onSelect: () => emit('exportJson'),
    })
  }
  return [items]
})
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
        <UButton
          v-if="inbox && inbox.unread_count && !confirm"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="confirm = true"
        >
          Alle gelesen
        </UButton>
        <template v-if="inbox && confirm">
          <UButton
            type="button"
            color="primary"
            variant="solid"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="emit('action', { action: 'read-all' })"
          >
            Alle {{ inbox.unread_count }} bestätigen
          </UButton>
          <UButton
            type="button"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            color="neutral"
            variant="ghost"
            @click="confirm = false"
          >
            Abbrechen
          </UButton>
        </template>
        <UButton
          type="button"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-refresh-cw"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="emit('refresh')"
        >
          Aktualisieren
        </UButton>
        <UDropdownMenu v-if="inbox" :items="moreItems" :content="{ align: 'end', sideOffset: 6 }">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            square
            icon="i-lucide-ellipsis"
            class="size-9 min-h-9 rounded-full"
            aria-label="Weitere Aktionen"
            title="Weitere Aktionen"
            :disabled="busy"
          />
        </UDropdownMenu>
      </div>
    </header>
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="query"
        class="min-w-0 flex-1 basis-56"
        label="Geladene Benachrichtigungen durchsuchen"
        placeholder="Geladene Nachrichten durchsuchen"
      />
      <UButton
        type="button"
        :color="unreadOnly ? 'primary' : 'neutral'"
        :variant="unreadOnly ? 'soft' : 'outline'"
        :class="['rounded-full', unreadOnly && 'ring-1 ring-inset ring-primary/25']"
        :aria-pressed="unreadOnly"
        :disabled="busy"
        @click="emit('toggleUnread')"
      >
        {{ unreadOnly ? 'Alle anzeigen' : 'Nur ungelesene' }}
      </UButton>
    </div>
    <div v-if="inbox && selectedCount" class="flex flex-wrap items-center gap-2">
      <span class="text-xs font-medium text-muted-foreground tabular-nums"
        >{{ selectedCount }} ausgewählt</span
      >
      <UButton
        type="button"
        color="primary"
        variant="solid"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('bulkMark', true)"
      >
        Als gelesen ({{ selectedCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('bulkMark', false)"
      >
        Als ungelesen ({{ selectedCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('clearSelection')"
      >
        Auswahl leeren
      </UButton>
    </div>
  </div>
</template>
