<script setup lang="ts">
import { ref } from 'vue'
import type { ChatMessage } from '~/lib/chat-history'
import { quickReactions } from '~/lib/chat-management'

defineProps<{
  message: ChatMessage
  busy: boolean
  copied: boolean
  canInlineEdit: boolean
  canDeleteAll: boolean
  showBodyCopy: boolean
  showThreadActions: boolean
}>()

const emit = defineEmits<{
  copy: []
  startEdit: []
  download: []
  reply: []
  react: [emoji: string]
  remove: [mode: 'remove' | 'hide']
  context: []
  options: []
}>()

const reactOpen = ref(false)
const deleteOpen = ref(false)

function pickReaction(emoji: string) {
  reactOpen.value = false
  emit('react', emoji)
}

function confirmRemove(mode: 'remove' | 'hide') {
  deleteOpen.value = false
  emit('remove', mode)
}
</script>

<template>
  <div class="flex flex-wrap items-center gap-1">
    <UButton
      v-if="showBodyCopy"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      class="rounded-full"
      :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
      aria-label="Nachrichtentext kopieren"
      title="Nachrichtentext kopieren"
      :disabled="busy"
      @click="emit('copy')"
    />
    <UButton
      v-if="canInlineEdit"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      class="rounded-full"
      icon="i-lucide-pencil"
      aria-label="Nachricht bearbeiten"
      title="Nachricht bearbeiten"
      :disabled="busy"
      @click="emit('startEdit')"
    />
    <UButton
      v-if="message.document_id"
      color="neutral"
      variant="outline"
      size="sm"
      icon="i-lucide-paperclip"
      :disabled="busy"
      @click="emit('download')"
    >
      Anhang laden
    </UButton>
    <UButton
      v-if="showThreadActions"
      color="neutral"
      variant="ghost"
      size="sm"
      icon="i-lucide-reply"
      :disabled="busy"
      @click="emit('reply')"
    >
      Antworten
    </UButton>
    <UPopover
      v-if="showThreadActions"
      v-model:open="reactOpen"
      :content="{ align: 'start', side: 'bottom', sideOffset: 6 }"
      :ui="{ content: 'w-auto p-1.5' }"
    >
      <UButton
        color="neutral"
        variant="ghost"
        size="sm"
        square
        class="rounded-full"
        icon="i-lucide-smile-plus"
        aria-label="Reaktion hinzufügen"
        title="Reaktion hinzufügen"
        :disabled="busy"
      />
      <template #content>
        <div class="flex items-center gap-1" role="group" aria-label="Schnellreaktionen">
          <UButton
            v-for="emoji in quickReactions"
            :key="emoji"
            :color="message.reactions.some((r) => r.emoji === emoji && r.mine) ? 'primary' : 'neutral'"
            :variant="message.reactions.some((r) => r.emoji === emoji && r.mine) ? 'soft' : 'ghost'"
            size="sm"
            square
            class="rounded-full"
            :aria-label="'Reaktion ' + emoji"
            :aria-pressed="message.reactions.some((r) => r.emoji === emoji && r.mine)"
            :disabled="busy"
            @click="pickReaction(emoji)"
          >
            {{ emoji }}
          </UButton>
        </div>
      </template>
    </UPopover>
    <UPopover
      v-if="showThreadActions"
      v-model:open="deleteOpen"
      :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
      :ui="{ content: 'grid w-60 gap-2 p-3' }"
    >
      <UButton
        color="neutral"
        variant="ghost"
        size="sm"
        square
        class="rounded-full text-muted hover:text-error"
        icon="i-lucide-trash-2"
        aria-label="Nachricht löschen"
        title="Nachricht löschen"
        :disabled="busy"
      />
      <template #content>
        <p class="text-xs text-muted">
          {{
            canDeleteAll
              ? 'Diese Nachricht für alle löschen oder nur für dich ausblenden?'
              : 'Diese Nachricht für dich ausblenden?'
          }}
        </p>
        <div class="flex flex-wrap justify-end gap-1.5">
          <UButton color="neutral" variant="outline" size="sm" @click="deleteOpen = false">Abbrechen</UButton>
          <UButton
            v-if="canDeleteAll"
            color="neutral"
            variant="outline"
            size="sm"
            :disabled="busy"
            @click="confirmRemove('hide')"
          >
            Ausblenden
          </UButton>
          <UButton
            color="error"
            variant="solid"
            size="sm"
            :disabled="busy"
            @click="confirmRemove(canDeleteAll ? 'remove' : 'hide')"
          >
            {{ canDeleteAll ? 'Löschen' : 'Ausblenden' }}
          </UButton>
        </div>
      </template>
    </UPopover>
    <UButton
      v-if="showThreadActions"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      class="rounded-full"
      icon="i-lucide-link-2"
      :disabled="busy"
      aria-label="Nachricht im Kontext öffnen"
      @click="emit('context')"
    />
    <UButton
      v-if="showThreadActions"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      class="rounded-full"
      icon="i-lucide-ellipsis"
      aria-label="Nachrichtenaktionen"
      :disabled="busy"
      @click="emit('options')"
    />
  </div>
</template>
