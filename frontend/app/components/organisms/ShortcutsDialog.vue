<script setup lang="ts">
import { computed } from 'vue'
import { pickText, type AppLocale } from '~/lib/i18n'

const props = withDefaults(
  defineProps<{
    open: boolean
    chordTargets?: Readonly<Record<string, string>>
    locale?: AppLocale
  }>(),
  { locale: 'de' },
)
const emit = defineEmits<{ 'update:open': [value: boolean] }>()

type ShortcutRow = { keys: readonly string[]; altKeys?: readonly string[]; label: string }

const generalShortcuts = computed<readonly ShortcutRow[]>(() => [
  { keys: ['Strg/⌘', 'K'], label: pickText(props.locale, 'Schnellsuche öffnen', 'Open quick search') },
  {
    keys: ['['],
    altKeys: [pickText(props.locale, 'Strg/⌘', 'Ctrl/⌘'), 'B'],
    label: pickText(props.locale, 'Seitenleiste ein-/ausklappen', 'Toggle sidebar'),
  },
  { keys: ['?'], label: pickText(props.locale, 'Tastaturkürzel anzeigen', 'Show keyboard shortcuts') },
  { keys: ['Esc'], label: pickText(props.locale, 'Dialog oder Menü schließen', 'Close dialog or menu') },
])

function labelForTarget(chord: string, destination: string): string {
  switch (chord) {
    case 'o':
      return pickText(props.locale, 'Übersicht', 'Overview')
    case 'c':
      return destination === '/learning'
        ? pickText(props.locale, 'Meine Kurse', 'My courses')
        : pickText(props.locale, 'Kurse', 'Courses')
    case 'k':
      return destination === '/timetable'
        ? pickText(props.locale, 'Stundenplan', 'Timetable')
        : pickText(props.locale, 'Kalender', 'Calendar')
    case 'j':
      return pickText(props.locale, 'Stellenbörse', 'Job board')
    case 'm':
      return pickText(props.locale, 'Chats', 'Chats')
    case 'f':
      return destination === '/admin/finance'
        ? pickText(props.locale, 'Finanzverwaltung', 'Finance administration')
        : destination === '/client/finance'
          ? pickText(props.locale, 'Unternehmensfinanzen', 'Company finance')
          : pickText(props.locale, 'Finanzen', 'Finance')
    case 'n':
      return pickText(props.locale, 'Benachrichtigungen', 'Notifications')
    case 's':
      return pickText(props.locale, 'Einstellungen', 'Settings')
    case 'p':
      return pickText(props.locale, 'Mein Profil', 'My profile')
    default:
      return destination
  }
}

const chordOrder = ['o', 'c', 'k', 'j', 'm', 'f', 'n', 's', 'p'] as const

const navigationShortcuts = computed<readonly ShortcutRow[]>(() => {
  if (!props.chordTargets) {
    return [
      { keys: ['g', 'o'], label: pickText(props.locale, 'Übersicht', 'Overview') },
      { keys: ['g', 'c'], label: pickText(props.locale, 'Kurse', 'Courses') },
      { keys: ['g', 'k'], label: pickText(props.locale, 'Kalender', 'Calendar') },
      { keys: ['g', 'j'], label: pickText(props.locale, 'Stellenbörse', 'Job board') },
      { keys: ['g', 'm'], label: pickText(props.locale, 'Chats', 'Chats') },
      { keys: ['g', 'f'], label: pickText(props.locale, 'Finanzen', 'Finance') },
      { keys: ['g', 'n'], label: pickText(props.locale, 'Benachrichtigungen', 'Notifications') },
      { keys: ['g', 's'], label: pickText(props.locale, 'Einstellungen', 'Settings') },
      { keys: ['g', 'p'], label: pickText(props.locale, 'Mein Profil', 'My profile') },
    ]
  }
  const rows: ShortcutRow[] = []
  for (const key of chordOrder) {
    const destination = props.chordTargets[key]
    if (destination) rows.push({ keys: ['g', key], label: labelForTarget(key, destination) })
  }
  return rows
})
</script>

<template>
  <UModal
    :open="open"
    :title="pickText(locale, 'Tastaturkürzel', 'Keyboard shortcuts')"
    :description="
      pickText(
        locale,
        'Schnellbefehle für Suche, Dialoge und direkte Seitennavigation.',
        'Quick commands for search, dialogs and direct page navigation.',
      )
    "
    :ui="{ content: 'w-[min(30rem,calc(100%-2rem))]' }"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <div class="grid gap-5 text-sm">
        <section :aria-label="pickText(locale, 'Allgemeine Kürzel', 'General shortcuts')" class="grid gap-2">
          <h3 class="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            {{ pickText(locale, 'Allgemein', 'General') }}
          </h3>
          <ul class="grid gap-1.5">
            <li
              v-for="item in generalShortcuts"
              :key="item.label"
              class="flex items-center justify-between gap-3 rounded-xl border border-hairline/70 bg-surface-muted/40 px-3 py-2"
            >
              <span>{{ item.label }}</span>
              <span class="flex shrink-0 items-center gap-1">
                <kbd
                  v-for="key in item.keys"
                  :key="key"
                  class="rounded border border-hairline bg-card px-1.5 py-0.5 font-sans text-xs font-medium text-muted-foreground"
                >
                  {{ key }}
                </kbd>
                <template v-if="item.altKeys?.length">
                  <span class="text-xs text-muted-foreground" aria-hidden="true">/</span>
                  <kbd
                    v-for="key in item.altKeys"
                    :key="key"
                    class="rounded border border-hairline bg-card px-1.5 py-0.5 font-sans text-xs font-medium text-muted-foreground"
                  >
                    {{ key }}
                  </kbd>
                </template>
              </span>
            </li>
          </ul>
        </section>

        <section
          v-if="navigationShortcuts.length"
          :aria-label="pickText(locale, 'Navigation', 'Navigation')"
          class="grid gap-2"
        >
          <h3 class="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            {{ pickText(locale, 'Navigation (nacheinander drücken)', 'Navigation (press in sequence)') }}
          </h3>
          <ul class="grid gap-1.5">
            <li
              v-for="item in navigationShortcuts"
              :key="item.label"
              class="flex items-center justify-between gap-3 rounded-xl border border-hairline/70 bg-surface-muted/40 px-3 py-2"
            >
              <span>{{ item.label }}</span>
              <span class="flex shrink-0 items-center gap-1">
                <template v-for="(key, index) in item.keys" :key="key">
                  <span v-if="index > 0" class="text-xs text-muted-foreground" aria-hidden="true">+</span>
                  <kbd
                    class="rounded border border-hairline bg-card px-1.5 py-0.5 font-mono text-xs font-medium text-muted-foreground"
                  >
                    {{ key }}
                  </kbd>
                </template>
              </span>
            </li>
          </ul>
        </section>
      </div>
    </template>
    <template #footer>
      <p class="text-xs text-muted-foreground">
        {{
          pickText(
            locale,
            'Kürzel sind in Textfeldern und geöffneten Dialogen deaktiviert.',
            'Shortcuts are disabled inside text fields and open dialogs.',
          )
        }}
      </p>
    </template>
  </UModal>
</template>
