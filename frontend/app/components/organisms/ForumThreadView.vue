<script setup lang="ts">
import { Check, Link2, Smile } from 'lucide-vue-next'
import { defineAsyncComponent, nextTick, onScopeDispose, ref, watch, type ComponentPublicInstance } from 'vue'
import ForumPostItem from '~/components/organisms/ForumPostItem.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { editable, type ForumAction, type ForumContext } from '~/lib/forum'

const ChatEmojiStickerPicker = defineAsyncComponent(
  () => import('~/components/molecules/ChatEmojiStickerPicker.vue'),
)

const props = defineProps<{
  context: ForumContext
  categories: ForumContext['categories']
  compose: boolean
  busy: boolean
  actionTick?: number
}>()

const editorOpen = ref(props.compose)
const copiedLink = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copyTimer))
watch(
  () => props.compose,
  (value) => {
    editorOpen.value = value
  },
)

async function copyThreadLink() {
  const id = props.context.selected?.id
  if (!id || typeof window === 'undefined' || !navigator.clipboard?.writeText) return
  try {
    const url = new URL('/chats/forum?thread=' + id, window.location.origin).toString()
    await navigator.clipboard.writeText(url)
    copiedLink.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copiedLink.value = false
    }, 2000)
  } catch {
    /* Clipboard access may be denied in restricted browser contexts. */
  }
}

const title = defineModel<string>('title', { required: true })
const category = defineModel<string>('category', { required: true })
const message = defineModel<string>('message', { required: true })
const quote = defineModel<string>('quote', { required: true })

defineEmits<{
  action: [input: ForumAction]
  topic: []
  reply: []
  'delete-thread': []
}>()

const composeTextarea = ref<ComponentPublicInstance | HTMLTextAreaElement>()
const replyTextarea = ref<ComponentPublicInstance | HTMLTextAreaElement>()
const composeEmojiLoaded = ref(false)
const composeEmojiOpen = ref(false)
const replyEmojiLoaded = ref(false)
const replyEmojiOpen = ref(false)

function openEmojiPicker(source: 'compose' | 'reply') {
  if (source === 'compose') {
    composeEmojiLoaded.value = true
    composeEmojiOpen.value = true
  } else {
    replyEmojiLoaded.value = true
    replyEmojiOpen.value = true
  }
}

function resolveTextarea(
  target: ComponentPublicInstance | HTMLTextAreaElement | undefined,
): HTMLTextAreaElement | null {
  if (!target) return null
  if (target instanceof HTMLTextAreaElement) return target
  return target.$el instanceof HTMLTextAreaElement ? target.$el : null
}

async function insertEmoji(emoji: string, source: 'compose' | 'reply') {
  const el = resolveTextarea(source === 'compose' ? composeTextarea.value : replyTextarea.value)
  const current = message.value
  const start = el?.selectionStart ?? current.length
  const end = el?.selectionEnd ?? current.length
  const next = current.slice(0, start) + emoji + current.slice(end)
  if (next.length > 40000) return
  message.value = next
  await nextTick()
  const after = start + emoji.length
  const target = resolveTextarea(source === 'compose' ? composeTextarea.value : replyTextarea.value)
  if (target) {
    target.focus()
    target.setSelectionRange(after, after)
  }
}
</script>

<template>
  <Card v-if="context.selected" accent="blue" class="space-y-3 rounded-2xl p-5">
    <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
      <Badge variant="tone">{{ context.selected.category_label_de }}</Badge>
      <Badge v-if="context.selected.pinned" variant="info">Angeheftet</Badge>
      <Badge v-if="context.selected.locked" variant="warning">Gesperrt</Badge>
      <Badge v-if="context.selected.archived" variant="neutral">Archiviert</Badge>
    </div>
    <h3 class="font-display text-xl font-semibold wrap-anywhere">{{ context.selected.title }}</h3>
    <div class="flex flex-wrap gap-2">
      <Button
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="$emit('action', { action: 'subscribe' })"
        >{{ context.selected.subscribed ? 'Abo beenden' : 'Abonnieren' }}</Button
      >
      <Button variant="outline" size="sm" shape="pill" @click="copyThreadLink">
        <Check v-if="copiedLink" class="size-3.5" aria-hidden="true" />
        <Link2 v-else class="size-3.5" aria-hidden="true" />
        {{ copiedLink ? 'Link kopiert' : 'Link zum Thema kopieren' }}
      </Button>
      <Button v-if="context.selected.accepted_post_id" variant="tinted" size="sm" shape="pill" as-child>
        <a :href="'#post-' + context.selected.accepted_post_id">Zur Lösung</a>
      </Button>
      <template v-if="context.moderator">
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('action', { action: 'pinned' })"
          >{{ context.selected.pinned ? 'Lösen' : 'Anheften' }}</Button
        >
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('action', { action: 'locked' })"
          >{{ context.selected.locked ? 'Entsperren' : 'Sperren' }}</Button
        >
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('action', { action: 'archived' })"
          >{{ context.selected.archived ? 'Wiederherstellen' : 'Archivieren' }}</Button
        >
        <Button
          variant="ghost"
          size="sm"
          shape="pill"
          class="text-destructive"
          :disabled="busy"
          @click="$emit('delete-thread')"
          >Endgültig löschen</Button
        >
      </template>
    </div>
  </Card>
  <Disclosure
    v-if="
      compose ||
      (context.selected?.metadata_version &&
        (context.moderator || (context.selected.owner_id === context.actor && editable(context.selected))))
    "
    v-model:open="editorOpen"
    :label="compose ? 'Neues Thema' : 'Thema bearbeiten'"
    class="rounded-2xl"
  >
    <form class="grid gap-3" @submit.prevent="$emit('topic')">
      <label class="grid gap-1 text-sm font-medium"
        >Titel<Input v-model="title" required maxlength="200"
      /></label>
      <label class="grid gap-1 text-sm font-medium">
        Kategorie<Select v-model="category" required>
          <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.label_de }}</option>
        </Select>
      </label>
      <label v-if="compose" class="grid gap-1 text-sm font-medium">
        Beitrag<Textarea
          ref="composeTextarea"
          v-model="message"
          required
          maxlength="40000"
          placeholder="## Überschrift oder > Zitat"
        />
      </label>
      <div class="flex flex-wrap items-center gap-2">
        <Button type="submit" shape="pill" :disabled="busy || !categories.length">{{
          compose ? 'Thema erstellen' : 'Thema speichern'
        }}</Button>
        <template v-if="compose">
          <ChatEmojiStickerPicker
            v-if="composeEmojiLoaded"
            v-model:open="composeEmojiOpen"
            :show-stickers="false"
            label="Emoji einfügen"
            :disabled="busy"
            @select-emoji="insertEmoji($event, 'compose')"
          />
          <Button
            v-else
            variant="ghost"
            size="icon"
            aria-label="Emoji einfügen"
            title="Emoji einfügen"
            :disabled="busy"
            @click="openEmojiPicker('compose')"
          >
            <Smile aria-hidden="true" />
          </Button>
        </template>
      </div>
    </form>
  </Disclosure>
  <ForumPostItem
    v-for="post in context.posts"
    :key="post.id"
    :context="context"
    :post="post"
    :busy="busy"
    :action-tick="actionTick"
    @action="$emit('action', $event)"
  />
  <Card
    v-if="context.selected && editable(context.selected) && context.posts.length < 500"
    accent="blue"
    class="rounded-2xl p-5"
  >
    <form class="grid gap-3" @submit.prevent="$emit('reply')">
      <div v-if="quote" class="space-y-2">
        <blockquote
          class="max-h-36 overflow-auto rounded-e-lg border-s-2 border-tone bg-surface-muted/40 py-2 ps-3 pe-2 text-sm whitespace-pre-wrap text-muted-foreground"
        >
          {{ quote }}
        </blockquote>
        <Button variant="ghost" size="sm" shape="pill" @click="quote = ''">Zitat entfernen</Button>
      </div>
      <label class="grid gap-1 text-sm font-medium">
        Antwort<Textarea
          id="forum-response"
          ref="replyTextarea"
          v-model="message"
          required
          maxlength="40000"
          placeholder="## Überschrift oder > Zitat"
        />
      </label>
      <div class="flex flex-wrap items-center gap-2">
        <Button type="submit" shape="pill" :disabled="busy || !message.trim()">Antwort senden</Button>
        <ChatEmojiStickerPicker
          v-if="replyEmojiLoaded"
          v-model:open="replyEmojiOpen"
          :show-stickers="false"
          label="Emoji einfügen"
          :disabled="busy"
          @select-emoji="insertEmoji($event, 'reply')"
        />
        <Button
          v-else
          variant="ghost"
          size="icon"
          aria-label="Emoji einfügen"
          title="Emoji einfügen"
          :disabled="busy"
          @click="openEmojiPicker('reply')"
        >
          <Smile aria-hidden="true" />
        </Button>
      </div>
    </form>
  </Card>
  <p v-else-if="context.selected" class="text-sm text-muted-foreground">Keine weiteren Antworten möglich.</p>
</template>
