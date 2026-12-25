<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onScopeDispose,
  ref,
  watch,
  type ComponentPublicInstance,
} from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import ForumPostItem from '~/components/organisms/ForumPostItem.vue'
import { editable, type ForumAction, type ForumContext } from '~/lib/forum'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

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

const categoryItems = computed(() => props.categories.map((c) => selectItem(c.label_de, c.id)))

function resolveTextarea(
  target: ComponentPublicInstance | HTMLTextAreaElement | undefined,
): HTMLTextAreaElement | null {
  if (!target) return null
  if (target instanceof HTMLTextAreaElement) return target
  if (target.$el instanceof HTMLTextAreaElement) return target.$el
  if (target.$el instanceof Element) return target.$el.querySelector('textarea')
  return null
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
  <UCard
    v-if="context.selected"
    :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']"
    :ui="{ body: 'space-y-3 p-5' }"
  >
    <div class="flex flex-wrap items-center gap-2 text-sm text-muted">
      <UBadge color="neutral" variant="soft" class="bg-tone/15 text-tone ring-1 ring-inset ring-tone/30">{{
        context.selected.category_label_de
      }}</UBadge>
      <UBadge v-if="context.selected.pinned" color="info" variant="soft">Angeheftet</UBadge>
      <UBadge v-if="context.selected.locked" color="warning" variant="soft">Gesperrt</UBadge>
      <UBadge v-if="context.selected.archived" color="neutral" variant="outline">Archiviert</UBadge>
    </div>
    <h3 class="font-display text-xl font-semibold wrap-anywhere">{{ context.selected.title }}</h3>
    <div class="flex flex-wrap gap-2">
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="$emit('action', { action: 'subscribe' })"
        >{{ context.selected.subscribed ? 'Abo beenden' : 'Abonnieren' }}</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        :icon="copiedLink ? 'i-lucide-check' : 'i-lucide-link-2'"
        class="rounded-full"
        @click="copyThreadLink"
      >
        {{ copiedLink ? 'Link kopiert' : 'Link zum Thema kopieren' }}
      </UButton>
      <UButton
        v-if="context.selected.accepted_post_id"
        :href="'#post-' + context.selected.accepted_post_id"
        color="primary"
        variant="soft"
        size="sm"
        class="rounded-full ring-1 ring-inset ring-primary/25"
      >
        Zur Lösung
      </UButton>
      <template v-if="context.moderator">
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('action', { action: 'pinned' })"
          >{{ context.selected.pinned ? 'Lösen' : 'Anheften' }}</UButton
        >
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('action', { action: 'locked' })"
          >{{ context.selected.locked ? 'Entsperren' : 'Sperren' }}</UButton
        >
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('action', { action: 'archived' })"
          >{{ context.selected.archived ? 'Wiederherstellen' : 'Archivieren' }}</UButton
        >
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full text-error"
          :disabled="busy"
          @click="$emit('delete-thread')"
          >Endgültig löschen</UButton
        >
      </template>
    </div>
  </UCard>
  <PortalDisclosure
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
        >Titel<UInput v-model="title" required maxlength="200"
      /></label>
      <label class="grid gap-1 text-sm font-medium">
        Kategorie<USelect
          :model-value="toSelectValue(category)"
          :items="categoryItems"
          value-key="value"
          label-key="label"
          required
          @update:model-value="category = fromSelectValue($event)"
        />
      </label>
      <label v-if="compose" class="grid gap-1 text-sm font-medium">
        Beitrag<UTextarea
          ref="composeTextarea"
          v-model="message"
          required
          maxlength="40000"
          placeholder="## Überschrift oder > Zitat"
        />
      </label>
      <div class="flex flex-wrap items-center gap-2">
        <UButton type="submit" class="rounded-full" :disabled="busy || !categories.length">{{
          compose ? 'Thema erstellen' : 'Thema speichern'
        }}</UButton>
        <template v-if="compose">
          <ChatEmojiStickerPicker
            v-if="composeEmojiLoaded"
            v-model:open="composeEmojiOpen"
            :show-stickers="false"
            label="Emoji einfügen"
            :disabled="busy"
            @select-emoji="insertEmoji($event, 'compose')"
          />
          <UButton
            v-else
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            icon="i-lucide-smile"
            aria-label="Emoji einfügen"
            title="Emoji einfügen"
            :disabled="busy"
            @click="openEmojiPicker('compose')"
          />
        </template>
      </div>
    </form>
  </PortalDisclosure>
  <ForumPostItem
    v-for="post in context.posts"
    :key="post.id"
    :context="context"
    :post="post"
    :busy="busy"
    :action-tick="actionTick"
    @action="$emit('action', $event)"
  />
  <UCard
    v-if="context.selected && editable(context.selected) && context.posts.length < 500"
    :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']"
    :ui="{ body: 'p-5' }"
  >
    <form class="grid gap-3" @submit.prevent="$emit('reply')">
      <div v-if="quote" class="space-y-2">
        <blockquote
          class="max-h-36 overflow-auto rounded-e-lg border-s-2 border-tone bg-surface-muted/40 py-2 ps-3 pe-2 text-sm whitespace-pre-wrap text-muted"
        >
          {{ quote }}
        </blockquote>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          @click="quote = ''"
          >Zitat entfernen</UButton
        >
      </div>
      <label class="grid gap-1 text-sm font-medium">
        Antwort<UTextarea
          id="forum-response"
          ref="replyTextarea"
          v-model="message"
          required
          maxlength="40000"
          placeholder="## Überschrift oder > Zitat"
        />
      </label>
      <div class="flex flex-wrap items-center gap-2">
        <UButton type="submit" class="rounded-full" :disabled="busy || !message.trim()"
          >Antwort senden</UButton
        >
        <ChatEmojiStickerPicker
          v-if="replyEmojiLoaded"
          v-model:open="replyEmojiOpen"
          :show-stickers="false"
          label="Emoji einfügen"
          :disabled="busy"
          @select-emoji="insertEmoji($event, 'reply')"
        />
        <UButton
          v-else
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          icon="i-lucide-smile"
          aria-label="Emoji einfügen"
          title="Emoji einfügen"
          :disabled="busy"
          @click="openEmojiPicker('reply')"
        />
      </div>
    </form>
  </UCard>
  <p v-else-if="context.selected" class="text-sm text-muted">Keine weiteren Antworten möglich.</p>
</template>
