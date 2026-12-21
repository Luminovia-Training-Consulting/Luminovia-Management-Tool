<script setup lang="ts">
import { AtSign, Paperclip, Send, X } from 'lucide-vue-next'
import { ref } from 'vue'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Textarea from '~/components/ui/Textarea.vue'
import type { ChatAttachment } from '~/lib/chat-actions'
import type { ChatMention, ChatMessage } from '~/lib/chat-history'
import { acceptedFiles } from '~/lib/document-upload'

defineProps<{
  attachment?: ChatAttachment
  retryFile?: File
  mentions: ChatMention[]
  reply?: ChatMessage
  busy: boolean
  loading: boolean
  hasFailure: boolean
}>()

const draft = defineModel<string>('draft', { required: true })

defineEmits<{
  send: []
  reply: [id?: string]
  remove: []
  upload: [file: File]
  mention: []
}>()

const showPicker = ref(false)
</script>

<template>
  <form class="space-y-2 border-t p-3" @submit.prevent="$emit('send')">
    <div v-if="reply" class="flex items-center justify-between gap-2 rounded-md bg-muted px-2 text-xs">
      <p class="truncate">Antwort an {{ reply.sender_name }} · {{ reply.body || 'Anhang' }}</p>
      <Button
        size="icon"
        variant="ghost"
        :disabled="busy"
        aria-label="Antwort abbrechen"
        @click="$emit('reply')"
        ><X aria-hidden="true"
      /></Button>
    </div>
    <div v-if="attachment" class="flex items-center justify-between gap-2 rounded-md bg-muted px-2 text-sm">
      <span class="truncate">{{ attachment.name }}</span
      ><Button
        variant="ghost"
        size="icon"
        aria-label="Anhang entfernen"
        :disabled="busy"
        @click="$emit('remove')"
        ><X aria-hidden="true"
      /></Button>
    </div>
    <FilePicker
      v-else-if="showPicker"
      :accept="acceptedFiles"
      label="Datei als Anhang hochladen"
      :disabled="busy || hasFailure || loading"
      @select="$emit('upload', $event)"
    />
    <Button
      v-if="retryFile && !attachment"
      variant="outline"
      size="sm"
      :disabled="loading || busy || hasFailure"
      class="max-w-full"
      @click="$emit('upload', retryFile)"
      ><span class="truncate">{{ retryFile.name }} erneut hochladen</span></Button
    >
    <p v-if="mentions.length" class="truncate text-sm">
      {{ mentions.map((m) => '@' + m.display_name).join(' ') }}
    </p>
    <div class="flex items-end gap-1">
      <Button
        variant="ghost"
        size="icon"
        aria-label="Personen markieren"
        :disabled="busy || hasFailure || loading"
        @click="$emit('mention')"
        ><AtSign aria-hidden="true"
      /></Button>
      <Button
        v-if="!attachment"
        size="icon"
        variant="ghost"
        aria-label="Datei anhängen"
        :aria-pressed="showPicker"
        :disabled="busy || hasFailure"
        @click="showPicker = !showPicker"
        ><Paperclip aria-hidden="true"
      /></Button>
      <Textarea
        v-model="draft"
        rows="2"
        class="min-h-16 max-h-40"
        aria-label="Nachricht"
        placeholder="Nachricht schreiben"
        maxlength="8000"
        :disabled="busy || hasFailure"
      />
      <Button
        type="submit"
        size="icon"
        aria-label="Nachricht senden"
        :disabled="busy || hasFailure || (!draft.trim() && !attachment) || loading"
      >
        <Send aria-hidden="true" />
      </Button>
    </div>
  </form>
</template>
