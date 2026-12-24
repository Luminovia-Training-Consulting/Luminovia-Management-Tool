<script lang="ts">
export const STICKER_IDS = [
  'celebrate',
  'thumbsup',
  'rocket',
  'coffee',
  'check',
  'thanks',
  'question',
  'idea',
  'book',
  'calendar',
  'heart',
  'sparkles',
] as const

export type StickerId = (typeof STICKER_IDS)[number]

export interface StickerDefinition {
  id: StickerId
  label: string
  tone: string
  icon: string
}

export const STICKER_DEFS: readonly StickerDefinition[] = [
  { id: 'celebrate', label: 'Geschafft!', tone: 'tone-pink', icon: 'i-lucide-party-popper' },
  { id: 'thumbsup', label: 'Super!', tone: 'tone-blue', icon: 'i-lucide-thumbs-up' },
  { id: 'rocket', label: 'Los geht’s', tone: 'tone-lilac', icon: 'i-lucide-rocket' },
  { id: 'coffee', label: 'Kaffeepause', tone: 'tone-peach', icon: 'i-lucide-coffee' },
  { id: 'check', label: 'Erledigt', tone: 'tone-mint', icon: 'i-lucide-circle-check' },
  { id: 'thanks', label: 'Danke!', tone: 'tone-pink', icon: 'i-lucide-heart' },
  { id: 'question', label: 'Kurze Frage', tone: 'tone-yellow', icon: 'i-lucide-circle-help' },
  { id: 'idea', label: 'Gute Idee', tone: 'tone-yellow', icon: 'i-lucide-lightbulb' },
  { id: 'book', label: 'Lernstoff', tone: 'tone-blue', icon: 'i-lucide-book-open' },
  { id: 'calendar', label: 'Termin steht', tone: 'tone-mint', icon: 'i-lucide-calendar-check-2' },
  { id: 'heart', label: 'Klasse Team', tone: 'tone-peach', icon: 'i-lucide-heart' },
  { id: 'sparkles', label: 'Highlight', tone: 'tone-lilac', icon: 'i-lucide-sparkles' },
]

export const STICKER_MAP: ReadonlyMap<StickerId, StickerDefinition> = new Map(
  STICKER_DEFS.map((item) => [item.id, item]),
)

const STICKER_BODY_PATTERN = /^\[\[sticker:([a-z]+)\]\]$/

export function parseStickerId(body: string | null | undefined): StickerId | null {
  if (!body) return null
  const match = STICKER_BODY_PATTERN.exec(body.trim())
  if (!match) return null
  const candidate = match[1] as StickerId
  return STICKER_MAP.has(candidate) ? candidate : null
}

export function formatChatBodyPreview(body: string | null | undefined): string {
  const sticker = parseStickerId(body)
  if (sticker) return `[Sticker: ${STICKER_MAP.get(sticker)!.label}]`
  return body || 'Anhang'
}
</script>

<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import { chatTime, type ChatMessage } from '~/lib/chat-history'
import { quickReactions } from '~/lib/chat-management'

const props = defineProps<{
  message: ChatMessage
  mine: boolean
  busy: boolean
  anchor?: string
  editable?: boolean
  onSaveEdit?: (id: string, body: string) => Promise<boolean>
}>()
const emit = defineEmits<{
  options: [id: string]
  context: [id: string]
  reply: [id: string]
  download: [id: string]
  react: [id: string, emoji: string]
  remove: [id: string, mode: 'remove' | 'hide']
  edit: [id: string, body: string]
}>()

const reactOpen = ref(false)
const deleteOpen = ref(false)
const editing = ref(false)
const editDraft = ref('')
const editSaving = ref(false)
const copied = ref(false)
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copiedTimer))
const sticker = computed(() => {
  const id = parseStickerId(props.message.body)
  return id ? STICKER_MAP.get(id) : undefined
})
const canInlineEdit = computed(
  () => Boolean(props.editable) && !sticker.value && !props.message.deleted_at && props.anchor === undefined,
)
const canDeleteAll = computed(() => props.mine || Boolean(props.message.can_moderate))

watch(
  () => [props.message.id, props.message.content_version, props.message.deleted_at],
  () => {
    editing.value = false
    editDraft.value = ''
    editSaving.value = false
  },
)

function startInlineEdit() {
  if (!canInlineEdit.value) return
  editDraft.value = props.message.body
  editing.value = true
}

function cancelInlineEdit() {
  editing.value = false
  editDraft.value = ''
}

async function submitInlineEdit() {
  const next = editDraft.value.trim()
  if ((!next && !props.message.document_id) || props.busy || editSaving.value) return
  if (props.onSaveEdit) {
    editSaving.value = true
    try {
      const ok = await props.onSaveEdit(props.message.id, editDraft.value)
      if (ok) {
        editing.value = false
        editDraft.value = ''
      }
    } finally {
      editSaving.value = false
    }
    return
  }
  emit('edit', props.message.id, editDraft.value)
  editing.value = false
}

async function copyBody() {
  const text = props.message.body
  if (!text || sticker.value || props.message.deleted_at) return
  try {
    await navigator.clipboard.writeText(text)
    copied.value = true
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      copied.value = false
    }, 1800)
  } catch {
    copied.value = false
  }
}

function pickReaction(emoji: string) {
  reactOpen.value = false
  emit('react', props.message.id, emoji)
}
function confirmRemove(mode: 'remove' | 'hide') {
  deleteOpen.value = false
  emit('remove', props.message.id, mode)
}
</script>

<template>
  <li class="list-row-virtual flex" :class="{ 'justify-end': mine }">
    <article
      :aria-current="anchor === message.id ? 'true' : undefined"
      class="aria-current:ring-2 aria-current:ring-ring max-w-[94%] space-y-1.5 rounded-xl border p-2.5 text-sm wrap-anywhere sm:max-w-[88%] sm:p-3 md:max-w-[80%]"
      :class="mine ? 'bg-accent text-accent-foreground' : 'bg-card text-card-foreground'"
    >
      <header class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <strong class="text-xs">{{ mine ? 'Du' : message.sender_name }}</strong>
        <time :datetime="message.created_at" class="text-xs text-muted-foreground">
          {{ chatTime(message.created_at)
          }}{{ !message.deleted_at && message.edited_at ? ' · bearbeitet' : '' }}
        </time>
      </header>
      <p v-if="message.deleted_at" class="italic text-muted-foreground">Nachricht gelöscht</p>
      <template v-else>
        <UButton
          v-if="message.reply"
          type="button"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          class="h-auto w-full justify-start border-s-2 px-2 py-1 text-start text-xs text-muted-foreground"
          @click="$emit('context', message.reply.id)"
        >
          <span class="min-w-0"
            ><span class="sr-only">Ursprüngliche Nachricht öffnen · </span>
            <strong>{{ message.reply.sender_name }}</strong>
            <span class="line-clamp-2">{{ formatChatBodyPreview(message.reply.body) }}</span></span
          >
        </UButton>
        <p v-if="message.mentions?.length" class="text-xs font-medium text-primary">
          {{ message.mentions.map((m) => '@' + m.display_name).join(' ') }}
        </p>
        <div
          v-if="sticker"
          role="img"
          :aria-label="'Sticker: ' + sticker.label"
          :class="sticker.tone"
          class="relative inline-flex w-36 flex-col items-center gap-2 overflow-hidden rounded-2xl border border-tone/40 surface-tone px-4 py-4 shadow-xs"
        >
          <svg
            viewBox="0 0 120 40"
            aria-hidden="true"
            class="pointer-events-none absolute inset-x-0 top-1 h-8 w-full text-tone/35"
          >
            <circle cx="18" cy="14" r="3" fill="currentColor" />
            <circle cx="102" cy="10" r="2.5" fill="currentColor" />
            <path d="M28 6l1.5 3.5L33 11l-3.5 1.5L28 16l-1.5-3.5L23 11l3.5-1.5Z" fill="currentColor" />
            <path d="M92 20l1.2 2.8L96 24l-2.8 1.2L92 28l-1.2-2.8L88 24l2.8-1.2Z" fill="currentColor" />
          </svg>
          <span
            class="relative grid size-14 place-items-center rounded-2xl bg-card/80 text-tone shadow-2xs ring-1 ring-tone/30"
          >
            <UIcon :name="sticker.icon" class="size-8" aria-hidden="true" />
          </span>
          <span class="relative text-xs font-semibold tracking-tight text-foreground">{{
            sticker.label
          }}</span>
        </div>
        <form v-if="editing" class="grid gap-2" @submit.prevent="submitInlineEdit">
          <UTextarea
            v-model="editDraft"
            :rows="2"
            maxlength="8000"
            aria-label="Nachricht bearbeiten"
            :disabled="busy || editSaving"
            class="w-full"
            :ui="{ base: 'min-h-14 w-full' }"
            @keydown.escape.prevent="cancelInlineEdit"
          />
          <div class="flex flex-wrap justify-end gap-1.5">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="busy || editSaving"
              @click="cancelInlineEdit"
            >
              Abbrechen
            </UButton>
            <UButton
              type="submit"
              color="primary"
              variant="solid"
              size="sm"
              class="rounded-full"
              :disabled="busy || editSaving || (!editDraft.trim() && !message.document_id)"
            >
              {{ editSaving ? 'Speichert …' : 'Speichern' }}
            </UButton>
          </div>
        </form>
        <p v-else-if="message.body" class="whitespace-pre-wrap">{{ message.body }}</p>
        <div v-if="!editing" class="flex flex-wrap items-center gap-1">
          <UButton
            v-if="message.body && !sticker"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            class="rounded-full"
            :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
            aria-label="Nachrichtentext kopieren"
            title="Nachrichtentext kopieren"
            :disabled="busy"
            @click="copyBody"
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
            @click="startInlineEdit"
          />
          <UButton
            v-if="message.document_id"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-paperclip"
            :disabled="busy"
            @click="$emit('download', message.id)"
          >
            Anhang laden
          </UButton>
          <UButton
            v-if="anchor === undefined"
            color="neutral"
            variant="ghost"
            size="sm"
            icon="i-lucide-reply"
            :disabled="busy"
            @click="$emit('reply', message.id)"
          >
            Antworten
          </UButton>
          <UPopover
            v-if="anchor === undefined"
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
            v-if="anchor === undefined"
            v-model:open="deleteOpen"
            :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
            :ui="{ content: 'grid w-60 gap-2 p-3' }"
          >
            <UButton
              color="neutral"
              variant="ghost"
              size="sm"
              square
              class="rounded-full text-muted-foreground hover:text-destructive"
              icon="i-lucide-trash-2"
              aria-label="Nachricht löschen"
              title="Nachricht löschen"
              :disabled="busy"
            />
            <template #content>
              <p class="text-xs text-muted-foreground">
                {{
                  canDeleteAll
                    ? 'Diese Nachricht für alle löschen oder nur für dich ausblenden?'
                    : 'Diese Nachricht für dich ausblenden?'
                }}
              </p>
              <div class="flex flex-wrap justify-end gap-1.5">
                <UButton color="neutral" variant="outline" size="sm" @click="deleteOpen = false"
                  >Abbrechen</UButton
                >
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
            v-if="anchor === undefined"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            class="rounded-full"
            icon="i-lucide-link-2"
            :disabled="busy"
            aria-label="Nachricht im Kontext öffnen"
            @click="$emit('context', message.id)"
          />
          <UButton
            v-if="anchor === undefined"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            class="rounded-full"
            icon="i-lucide-ellipsis"
            aria-label="Nachrichtenaktionen"
            :disabled="busy"
            @click="$emit('options', message.id)"
          />
        </div>
        <ul v-if="message.reactions.length" class="flex flex-wrap gap-1" aria-label="Reaktionen">
          <li v-for="reaction in message.reactions" :key="reaction.emoji">
            <UButton
              size="sm"
              :color="reaction.mine ? 'primary' : 'neutral'"
              :variant="reaction.mine ? 'soft' : 'outline'"
              class="min-h-7 rounded-full px-2.5 py-0.5 text-xs tabular-nums"
              :aria-pressed="Boolean(reaction.mine)"
              :aria-label="`Reaktion ${reaction.emoji} (${reaction.count})`"
              :disabled="busy || anchor !== undefined"
              @click="emit('react', message.id, reaction.emoji)"
            >
              <span>{{ reaction.emoji }}</span>
              <span>{{ reaction.count }}</span>
            </UButton>
          </li>
        </ul>
      </template>
    </article>
  </li>
</template>
