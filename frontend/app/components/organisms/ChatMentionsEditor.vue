<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import type { ChatMention, ChatMessage } from '~/lib/chat-history'

const props = defineProps<{
  editing: boolean
  people: ChatMention[]
  chosen: ChatMention[]
  message?: ChatMessage
  busy: boolean
}>()

const body = defineModel<string>('body', { required: true })

const emit = defineEmits<{
  toggle: [person: ChatMention]
  saveEdit: []
  applyMentions: []
}>()

const has = (person: ChatMention) => props.chosen.some((p) => p.user_id === person.user_id)
</script>

<template>
  <div class="grid gap-3">
    <label v-if="editing">Nachricht bearbeiten<Textarea v-model="body" maxlength="8000" /></label>
    <h3 class="font-medium">Erwähnungen · {{ chosen.length }}/20</h3>
    <p v-if="!people.length">Keine verfügbaren Personen.</p>
    <div class="flex max-h-80 flex-wrap gap-2 overflow-auto">
      <Button
        v-for="person in people"
        :key="person.user_id"
        :aria-pressed="has(person)"
        :disabled="busy || (!has(person) && chosen.length >= 20)"
        :variant="has(person) ? 'default' : 'outline'"
        class="max-w-full"
        @click="emit('toggle', person)"
      >
        <span class="truncate">{{ person.display_name }}</span>
      </Button>
    </div>
    <Button
      v-if="editing && message?.content_version"
      :disabled="busy || (!body.trim() && !message.document_id)"
      @click="emit('saveEdit')"
      >Änderung speichern</Button
    >
    <Button v-else :disabled="busy" @click="emit('applyMentions')">Auswahl übernehmen</Button>
  </div>
</template>
