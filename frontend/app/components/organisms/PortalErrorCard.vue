<script setup lang="ts">
import { computed } from 'vue'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{ statusCode: number }>()
const emit = defineEmits<{ home: []; login: [] }>()

const isNotFound = computed(() => props.statusCode === 404)
const isDenied = computed(() => props.statusCode === 403)
const title = computed(() =>
  isNotFound.value ? 'Seite nicht gefunden' : isDenied.value ? 'Kein Zugriff' : 'Ein Fehler ist aufgetreten',
)
const description = computed(() =>
  isNotFound.value
    ? 'Die aufgerufene Adresse existiert nicht oder wurde verschoben.'
    : isDenied.value
      ? 'Du hast keine Berechtigung, diesen Bereich aufzurufen.'
      : 'Etwas ist schiefgelaufen. Bitte versuche es erneut oder kehre zur Übersicht zurück.',
)
const icon = computed(() =>
  isNotFound.value
    ? 'i-lucide-map-pin-off'
    : isDenied.value
      ? 'i-lucide-shield-alert'
      : 'i-lucide-triangle-alert',
)
</script>

<template>
  <main class="grid min-h-dvh place-items-center bg-canvas px-4 py-10 text-foreground">
    <UCard
      :class="[
        portalCardClass({ accent: isNotFound ? 'blue' : isDenied ? 'peach' : 'pink' }),
        'w-full max-w-lg rounded-3xl shadow-md',
      ]"
      :ui="{ body: 'grid justify-items-center gap-5 p-8 text-center' }"
    >
      <span class="grid size-14 place-items-center rounded-2xl bg-tone/15 text-tone">
        <UIcon :name="icon" class="size-7" aria-hidden="true" />
      </span>
      <div class="grid gap-2">
        <UBadge color="neutral" variant="soft" class="justify-self-center tabular-nums">
          Fehler {{ props.statusCode }}
        </UBadge>
        <h1 class="font-display text-2xl font-semibold tracking-tight">{{ title }}</h1>
        <p class="max-w-md text-sm text-muted-foreground">{{ description }}</p>
      </div>
      <div class="flex flex-wrap justify-center gap-2.5">
        <UButton
          color="primary"
          variant="solid"
          icon="i-lucide-home"
          class="btn-brand-gradient rounded-full text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          @click="emit('home')"
        >
          Zur Übersicht
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          icon="i-lucide-log-in"
          class="rounded-full"
          @click="emit('login')"
        >
          Zur Anmeldung
        </UButton>
      </div>
    </UCard>
  </main>
</template>
