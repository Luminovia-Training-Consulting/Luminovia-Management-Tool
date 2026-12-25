<script setup lang="ts">
import { defineAsyncComponent, nextTick, ref, watch, type ComponentPublicInstance } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { formatChatBodyPreview, type StickerId } from '~/components/molecules/ChatMessageRow.vue'
import type { ChatAttachment } from '~/lib/chat-actions'
import type { ChatMention, ChatMessage } from '~/lib/chat-history'
import { acceptedFiles } from '~/lib/document-upload'

const ChatEmojiStickerPicker = defineAsyncComponent(
  () => import('~/components/molecules/ChatEmojiStickerPicker.vue'),
)

const props = defineProps<{
  attachment?: ChatAttachment
  retryFile?: File
  mentions: ChatMention[]
  reply?: ChatMessage
  busy: boolean
  loading: boolean
  hasFailure: boolean
}>()

const draft = defineModel<string>('draft', { required: true })

const emit = defineEmits<{
  send: []
  reply: [id?: string]
  remove: []
  upload: [file: File]
  mention: []
  sticker: [id: StickerId]
}>()

const showPicker = ref(false)
const emojiLoaded = ref(false)
const emojiOpen = ref(false)
const textareaRef = ref<
  { textareaRef?: HTMLTextAreaElement | null } | ComponentPublicInstance | HTMLTextAreaElement
>()

watch(
  () => props.attachment,
  (val) => {
    if (val) showPicker.value = false
  },
)

function resolveTextarea(): HTMLTextAreaElement | null {
  const target = textareaRef.value
  if (!target) return null
  if (target instanceof HTMLTextAreaElement) return target
  if ('textareaRef' in target && target.textareaRef instanceof HTMLTextAreaElement) return target.textareaRef
  if ('$el' in target && target.$el instanceof HTMLElement) {
    return target.$el instanceof HTMLTextAreaElement ? target.$el : target.$el.querySelector('textarea')
  }
  return null
}

function submit() {
  if (props.busy || props.hasFailure || props.loading || (!draft.value.trim() && !props.attachment)) return
  showPicker.value = false
  emit('send')
}

function onFileSelect(file: File) {
  showPicker.value = false
  emit('upload', file)
}

function onKeydown(event: KeyboardEvent) {
  if (event.isComposing || event.key !== 'Enter') return
  if (event.ctrlKey || event.metaKey || !event.shiftKey) {
    event.preventDefault()
    submit()
  }
}

function openEmojiPicker() {
  emojiLoaded.value = true
  emojiOpen.value = true
}

async function insertEmoji(emoji: string) {
  const el = resolveTextarea()
  const current = draft.value
  const start = el?.selectionStart ?? current.length
  const end = el?.selectionEnd ?? current.length
  const next = current.slice(0, start) + emoji + current.slice(end)
  if (next.length > 8000) return
  draft.value = next
  await nextTick()
  const after = start + emoji.length
  const target = resolveTextarea()
  if (target) {
    target.focus()
    target.setSelectionRange(after, after)
  }
}

function onPaste(event: ClipboardEvent) {
  if (props.attachment || props.busy || props.hasFailure || props.loading) return
  const items = event.clipboardData?.items
  if (!items) return
  for (const item of items) {
    if (item.kind !== 'file') continue
    const raw = item.getAsFile()
    if (!raw) continue
    const hasName = Boolean(raw.name?.trim())
    const extension = raw.type.split('/')[1]?.replace(/[^a-z0-9]/gi, '') || 'bin'
    const file = hasName
      ? raw
      : new File([raw], `zwischenablage-${Date.now()}.${extension}`, {
          type: raw.type || 'application/octet-stream',
        })
    if (!event.clipboardData?.getData('text/plain')) event.preventDefault()
    showPicker.value = false
    emit('upload', file)
    return
  }
}
</script>

<template>
  <UForm :state="{ draft }" :loading-auto="false" class="space-y-2 border-t p-2.5 sm:p-3" @submit="submit">
    <div v-if="reply" class="flex items-center justify-between gap-2 rounded-md bg-muted px-2 text-xs">
      <p class="truncate">Antwort an {{ reply.sender_name }} · {{ formatChatBodyPreview(reply.body) }}</p>
      <UButton
        type="button"
        size="sm"
        square
        color="neutral"
        variant="ghost"
        icon="i-lucide-x"
        :disabled="busy"
        aria-label="Antwort abbrechen"
        @click="$emit('reply')"
      />
    </div>
    <div v-if="attachment" class="flex items-center justify-between gap-2 rounded-md bg-muted px-2 text-sm">
      <span class="truncate">{{ attachment.name }}</span
      ><UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        square
        icon="i-lucide-x"
        aria-label="Anhang entfernen"
        :disabled="busy"
        @click="$emit('remove')"
      />
    </div>
    <PortalFilePicker
      v-else-if="showPicker"
      :accept="acceptedFiles"
      label="Datei als Anhang hochladen"
      :disabled="busy || hasFailure || loading"
      @select="onFileSelect"
    />
    <UButton
      v-if="retryFile && !attachment"
      type="button"
      color="neutral"
      variant="outline"
      size="sm"
      :disabled="loading || busy || hasFailure"
      class="max-w-full"
      @click="$emit('upload', retryFile)"
      ><span class="truncate">{{ retryFile.name }} erneut hochladen</span></UButton
    >
    <p v-if="mentions.length" class="truncate text-sm">
      {{ mentions.map((m) => '@' + m.display_name).join(' ') }}
    </p>
    <div class="grid grid-cols-[1fr_auto] items-end gap-1.5 sm:flex sm:gap-1">
      <div class="col-span-2 flex items-center gap-0.5 sm:col-span-1 sm:shrink-0">
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          icon="i-lucide-at-sign"
          aria-label="Personen markieren"
          :disabled="busy || hasFailure || loading"
          @click="$emit('mention')"
        />
        <UButton
          v-if="!attachment"
          type="button"
          size="sm"
          square
          color="neutral"
          variant="ghost"
          icon="i-lucide-paperclip"
          aria-label="Datei anhängen"
          :aria-pressed="showPicker"
          :disabled="busy || hasFailure || loading"
          @click="showPicker = !showPicker"
        />
        <ChatEmojiStickerPicker
          v-if="emojiLoaded"
          v-model:open="emojiOpen"
          :disabled="busy || hasFailure || loading"
          @select-emoji="insertEmoji"
          @select-sticker="$emit('sticker', $event)"
        />
        <UButton
          v-else
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          icon="i-lucide-smile"
          aria-label="Emojis und Sticker"
          title="Emojis und Sticker"
          :disabled="busy || hasFailure || loading"
          @click="openEmojiPicker"
        />
      </div>
      <UTextarea
        ref="textareaRef"
        v-model="draft"
        :rows="2"
        class="min-w-0 flex-1"
        :ui="{ base: 'min-h-12 max-h-40 w-full sm:min-h-16' }"
        aria-label="Nachricht"
        placeholder="Nachricht schreiben (Enter zum Senden, Strg+V für Dateien)"
        maxlength="8000"
        :disabled="busy || hasFailure"
        @paste="onPaste"
        @keydown="onKeydown"
      />
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        size="sm"
        square
        icon="i-lucide-send"
        aria-label="Nachricht senden"
        :disabled="busy || hasFailure || (!draft.trim() && !attachment) || loading"
      />
    </div>
  </UForm>
</template>
