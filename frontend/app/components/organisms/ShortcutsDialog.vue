<script setup lang="ts">
import Dialog from '~/components/ui/Dialog.vue'

defineProps<{ open: boolean }>()
const emit = defineEmits<{ 'update:open': [value: boolean] }>()

type ShortcutRow = { keys: readonly string[]; label: string }

const generalShortcuts: readonly ShortcutRow[] = [
  { keys: ['Strg/⌘', 'K'], label: 'Schnellsuche öffnen' },
  { keys: ['?'], label: 'Tastaturkürzel anzeigen' },
  { keys: ['Esc'], label: 'Dialog oder Menü schließen' },
]

const navigationShortcuts: readonly ShortcutRow[] = [
  { keys: ['g', 'o'], label: 'Übersicht' },
  { keys: ['g', 'c'], label: 'Kurse' },
  { keys: ['g', 'k'], label: 'Kalender' },
  { keys: ['g', 'j'], label: 'Stellenbörse' },
  { keys: ['g', 'm'], label: 'Chats' },
  { keys: ['g', 'f'], label: 'Finanzen' },
]
</script>

<template>
  <Dialog
    :open="open"
    title="Tastaturkürzel"
    description="Schnellbefehle für Suche, Dialoge und direkte Seitennavigation."
    class="w-[min(30rem,calc(100%-2rem))]"
    @update:open="emit('update:open', $event)"
  >
    <div class="grid gap-5 text-sm">
      <section aria-label="Allgemeine Kürzel" class="grid gap-2">
        <h3 class="text-xs font-semibold tracking-wider text-muted-foreground uppercase">Allgemein</h3>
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
            </span>
          </li>
        </ul>
      </section>

      <section aria-label="Navigation" class="grid gap-2">
        <h3 class="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
          Navigation (nacheinander drücken)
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
    <template #footer>
      <p class="text-xs text-muted-foreground">
        Kürzel sind in Textfeldern und geöffneten Dialogen deaktiviert.
      </p>
    </template>
  </Dialog>
</template>
