<script setup lang="ts">
import { formatChatBodyPreview } from '~/components/molecules/ChatMessageRow.vue'
import type { ChatMessage } from '~/lib/chat-history'
import { canEdit, quickReactions, type MessageChange } from '~/lib/chat-management'

defineProps<{
  message: ChatMessage
  actor: string
  mode?: 'edit' | 'hide' | 'remove'
  pinned?: boolean
  canPin: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  startEdit: []
  setMode: [mode?: 'hide' | 'remove']
  update: [change: MessageChange]
}>()
</script>

<template>
  <div class="grid gap-3">
    <p class="max-h-40 overflow-auto whitespace-pre-wrap rounded-lg bg-muted p-3 [overflow-wrap:anywhere]">
      {{ formatChatBodyPreview(message.body) }}
    </p>
    <template v-if="mode === 'hide' || mode === 'remove'">
      <p>
        {{ mode === 'hide' ? 'Diese Nachricht für dich ausblenden?' : 'Diese Nachricht für alle löschen?' }}
      </p>
      <UButton :disabled="busy" color="error" variant="solid" @click="emit('update', { action: mode })"
        >Bestätigen</UButton
      >
      <UButton :disabled="busy" color="neutral" variant="outline" @click="emit('setMode', undefined)"
        >Abbrechen</UButton
      >
    </template>
    <template v-else>
      <div class="flex flex-wrap gap-1">
        <UButton
          v-for="emoji in quickReactions"
          :key="emoji"
          :aria-label="'Reaktion ' + emoji"
          size="md"
          square
          color="neutral"
          variant="outline"
          class="aria-pressed:border-primary"
          :aria-pressed="message.reactions.some((r) => r.emoji === emoji && r.mine)"
          :disabled="busy"
          @click="emit('update', { action: 'react', emoji })"
          >{{ emoji }}</UButton
        >
      </div>
      <UButton
        v-if="canEdit(message, actor)"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="emit('startEdit')"
        >Bearbeiten</UButton
      >
      <UButton
        v-if="canPin"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="emit('update', { action: 'pin' })"
        >{{ pinned ? 'Anheftung lösen' : 'Für alle anheften' }}</UButton
      >
      <UButton color="neutral" variant="outline" :disabled="busy" @click="emit('setMode', 'hide')"
        >Für mich ausblenden</UButton
      >
      <UButton
        v-if="message.can_moderate || message.sender_id === actor"
        color="error"
        variant="solid"
        :disabled="busy"
        @click="emit('setMode', 'remove')"
        >Für alle löschen</UButton
      >
    </template>
  </div>
</template>
