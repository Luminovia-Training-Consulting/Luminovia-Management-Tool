<script setup lang="ts">
import type { TabsItem } from '#ui/types'
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { STICKER_DEFS, type StickerId } from '~/components/molecules/ChatMessageRow.vue'

interface EmojiEntry {
  char: string
  keywords: string
}

interface EmojiCategory {
  id: string
  label: string
  emojis: readonly EmojiEntry[]
}

const props = withDefaults(
  defineProps<{
    disabled?: boolean
    showStickers?: boolean
    align?: 'start' | 'center' | 'end'
    side?: 'top' | 'right' | 'bottom' | 'left'
    label?: string
  }>(),
  {
    disabled: false,
    showStickers: true,
    align: 'center',
    side: 'top',
    label: 'Emojis und Sticker',
  },
)

const open = defineModel<boolean>('open', { default: false })

const emit = defineEmits<{
  'select-emoji': [emoji: string]
  'select-sticker': [id: StickerId]
}>()

const tab = ref<string | number>('emojis')
const pickerTabs: TabsItem[] = [
  { value: 'emojis', label: 'Emojis', slot: 'emojis' },
  { value: 'stickers', label: 'Sticker', slot: 'stickers' },
]
const search = ref('')

const categories: readonly EmojiCategory[] = [
  {
    id: 'frequent',
    label: 'Häufig',
    emojis: [
      { char: '😀', keywords: 'lächeln froh happy smile' },
      { char: '😊', keywords: 'freundlich lächeln blush' },
      { char: '😄', keywords: 'freude lachen grin' },
      { char: '😉', keywords: 'zwinkern wink' },
      { char: '😍', keywords: 'liebe herz love' },
      { char: '🤔', keywords: 'denken frage think' },
      { char: '😅', keywords: 'ups schweiß relief' },
      { char: '🙏', keywords: 'danke bitte thanks' },
      { char: '👏', keywords: 'applaus bravo clap' },
      { char: '🙌', keywords: 'hurra super yay' },
      { char: '🤝', keywords: 'handschlag deal team' },
      { char: '✨', keywords: 'glitzer highlight sparkles' },
    ],
  },
  {
    id: 'gestures',
    label: 'Reaktionen & Gesten',
    emojis: [
      { char: '👍', keywords: 'daumen hoch gut ok like thumbs up' },
      { char: '👎', keywords: 'daumen runter dislike' },
      { char: '❤️', keywords: 'herz liebe danke heart' },
      { char: '🎉', keywords: 'party feiern konfetti celebrate' },
      { char: '💡', keywords: 'idee tipp licht idea' },
      { char: '👀', keywords: 'augen sehen prüfen eyes' },
      { char: '✅', keywords: 'haken erledigt fertig check done' },
      { char: '🔥', keywords: 'feuer stark top fire' },
      { char: '💯', keywords: 'hundert perfekt 100' },
      { char: '⭐', keywords: 'stern favorit star' },
      { char: '💪', keywords: 'stark kraft power' },
      { char: '👋', keywords: 'hallo winken tschüss wave' },
    ],
  },
  {
    id: 'work',
    label: 'Lernen & Arbeit',
    emojis: [
      { char: '📚', keywords: 'bücher lernen studium books' },
      { char: '📖', keywords: 'buch lesen lesson' },
      { char: '📝', keywords: 'notiz schreiben dokument note' },
      { char: '📅', keywords: 'kalender termin datum calendar' },
      { char: '⏰', keywords: 'zeit uhr erinnerung alarm' },
      { char: '💻', keywords: 'laptop computer arbeit online' },
      { char: '📊', keywords: 'statistik diagramm chart' },
      { char: '📌', keywords: 'pin anheften wichtig' },
      { char: '📎', keywords: 'anhang büroklammer file' },
      { char: '🎓', keywords: 'abschluss kurs lehre graduate' },
      { char: '☕', keywords: 'kaffee pause coffee' },
      { char: '🚀', keywords: 'rakete start launch rocket' },
    ],
  },
  {
    id: 'symbols',
    label: 'Symbole & Hinweise',
    emojis: [
      { char: '❓', keywords: 'frage hilfe question' },
      { char: '❗', keywords: 'wichtig ausrufezeichen alert' },
      { char: '⚠️', keywords: 'warnung achtung warning' },
      { char: 'ℹ️', keywords: 'info hinweis' },
      { char: '➡️', keywords: 'pfeil weiter rechts' },
      { char: '🔔', keywords: 'glocke benachrichtigung bell' },
      { char: '🌟', keywords: 'stern glanz glow' },
      { char: '🎯', keywords: 'ziel fokus target' },
      { char: '🏆', keywords: 'pokal erfolg trophy' },
      { char: '🌈', keywords: 'regenbogen bunt rainbow' },
      { char: '☀️', keywords: 'sonne gut tag sun' },
      { char: '🌿', keywords: 'pflanze ruhe natur leaf' },
    ],
  },
]

const filteredCategories = computed(() => {
  const query = search.value.trim().toLowerCase()
  if (!query) return categories
  return categories
    .map((group) => ({
      ...group,
      emojis: group.emojis.filter((entry) => entry.char === query || entry.keywords.includes(query)),
    }))
    .filter((group) => group.emojis.length > 0)
})

function pickEmoji(emoji: string) {
  emit('select-emoji', emoji)
  open.value = false
}

function pickSticker(id: StickerId) {
  emit('select-sticker', id)
  open.value = false
}
</script>

<template>
  <UPopover
    v-model:open="open"
    :content="{ align: props.align, side: props.side, sideOffset: 6 }"
    :ui="{ content: 'w-[min(20rem,calc(100vw-1.5rem))] space-y-3 p-3' }"
  >
    <UButton
      type="button"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      icon="i-lucide-smile"
      :aria-label="props.label"
      :title="props.label"
      :disabled="props.disabled"
    />

    <template #content>
      <UTabs
        v-if="props.showStickers"
        v-model="tab"
        :items="pickerTabs"
        aria-label="Auswahlmodus"
        class="grid min-w-0 gap-3"
        :ui="{
          list: 'grid w-full grid-cols-2 rounded-xl p-1',
          trigger: 'min-h-11 rounded-lg px-2 py-1 text-xs lg:min-h-8',
          content: 'pt-1',
        }"
      >
        <template #emojis>
          <div class="space-y-2.5">
            <SearchField v-model="search" label="Emoji suchen" placeholder="Emoji suchen …" maxlength="40" />
            <div class="max-h-60 space-y-3 overflow-y-auto pe-1">
              <p v-if="!filteredCategories.length" class="py-4 text-center text-xs text-muted">
                Keine passenden Emojis gefunden.
              </p>
              <section v-for="group in filteredCategories" :key="group.id" class="space-y-1.5">
                <h3 class="text-[0.6875rem] font-semibold tracking-[0.08em] text-muted uppercase">
                  {{ group.label }}
                </h3>
                <div class="grid grid-cols-6 gap-1">
                  <UButton
                    v-for="entry in group.emojis"
                    :key="group.id + entry.char"
                    type="button"
                    color="neutral"
                    variant="ghost"
                    size="sm"
                    square
                    class="text-lg"
                    :aria-label="entry.char"
                    @click="pickEmoji(entry.char)"
                  >
                    {{ entry.char }}
                  </UButton>
                </div>
              </section>
            </div>
          </div>
        </template>
        <template #stickers>
          <div class="grid max-h-72 grid-cols-3 gap-2 overflow-y-auto pe-1">
            <UButton
              v-for="item in STICKER_DEFS"
              :key="item.id"
              type="button"
              color="neutral"
              variant="outline"
              class="h-auto flex-col gap-1.5 rounded-xl border-tone/35 surface-tone p-2.5 text-center hover:border-tone"
              :class="item.tone"
              :aria-label="'Sticker senden: ' + item.label"
              @click="pickSticker(item.id)"
            >
              <span
                class="relative grid size-10 place-items-center rounded-xl bg-default/85 text-tone shadow-2xs"
              >
                <svg
                  viewBox="0 0 40 40"
                  aria-hidden="true"
                  class="pointer-events-none absolute inset-0 size-full text-tone/30"
                >
                  <circle cx="8" cy="8" r="2" fill="currentColor" />
                  <circle cx="33" cy="10" r="1.5" fill="currentColor" />
                  <circle cx="31" cy="31" r="2" fill="currentColor" />
                </svg>
                <UIcon :name="item.icon" class="relative size-5" aria-hidden="true" />
              </span>
              <span class="text-[0.6875rem] leading-tight font-semibold text-foreground">{{
                item.label
              }}</span>
            </UButton>
          </div>
        </template>
      </UTabs>

      <div v-else class="space-y-2.5">
        <SearchField v-model="search" label="Emoji suchen" placeholder="Emoji suchen …" maxlength="40" />
        <div class="max-h-60 space-y-3 overflow-y-auto pe-1">
          <p v-if="!filteredCategories.length" class="py-4 text-center text-xs text-muted">
            Keine passenden Emojis gefunden.
          </p>
          <section v-for="group in filteredCategories" :key="group.id" class="space-y-1.5">
            <h3 class="text-[0.6875rem] font-semibold tracking-[0.08em] text-muted uppercase">
              {{ group.label }}
            </h3>
            <div class="grid grid-cols-6 gap-1">
              <UButton
                v-for="entry in group.emojis"
                :key="group.id + entry.char"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                square
                class="text-lg"
                :aria-label="entry.char"
                @click="pickEmoji(entry.char)"
              >
                {{ entry.char }}
              </UButton>
            </div>
          </section>
        </div>
      </div>
    </template>
  </UPopover>
</template>
