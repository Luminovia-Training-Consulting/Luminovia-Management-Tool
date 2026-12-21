<script setup lang="ts">
import { RefreshCw } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import type { Inbox } from '~/lib/notifications'
import type { NotificationAction } from '~/lib/notification-actions'

defineProps<{
  inbox?: Inbox
  zone: string
  unreadOnly: boolean
  busy: boolean
}>()

const query = defineModel<string>('query', { required: true })
const confirm = defineModel<boolean>('confirm', { required: true })

const emit = defineEmits<{
  refresh: []
  toggleUnread: []
  action: [value: NotificationAction]
}>()
</script>
<template>
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="text-lg font-semibold">Benachrichtigungen</h2>
      <p v-if="inbox" role="status" class="text-sm text-muted-foreground">
        {{ inbox.unread_count }} ungelesen · {{ zone }}
        <span v-if="inbox.quiet_active"> · Ruhezeit aktiv, davon {{ inbox.attention_count }} dringend</span>
      </p>
    </div>
    <Button variant="outline" :disabled="busy" @click="emit('refresh')"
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
    <Button variant="secondary" :aria-pressed="unreadOnly" :disabled="busy" @click="emit('toggleUnread')">
      {{ unreadOnly ? 'Alle anzeigen' : 'Nur ungelesene' }}
    </Button>
  </div>
  <div v-if="inbox" class="flex flex-wrap gap-2">
    <Button variant="outline" :disabled="busy" @click="emit('action', { action: 'refresh' })"
      >Erinnerungen abrufen</Button
    >
    <Button
      v-if="inbox.unread_count && !confirm"
      variant="outline"
      :disabled="busy"
      @click="confirm = true"
      >Alle als gelesen markieren</Button
    >
    <template v-if="confirm"
      ><Button :disabled="busy" @click="emit('action', { action: 'read-all' })"
        >Alle {{ inbox.unread_count }} bestätigen</Button
      ><Button :disabled="busy" variant="ghost" @click="confirm = false">Abbrechen</Button></template
    >
  </div>
</template>
