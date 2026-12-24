<script setup lang="ts">
defineProps<{
  mode: 'hub' | 'docs' | 'swagger'
  signedIn: boolean
  authorized: boolean
  interactive: boolean
}>()

defineEmits<{
  'toggle-auth': []
}>()
</script>

<template>
  <div v-if="mode === 'docs'" class="flex flex-wrap items-center justify-between gap-3">
    <UAlert
      role="status"
      :color="interactive ? 'warning' : 'info'"
      variant="soft"
      class="min-w-0 flex-1"
      :description="
        !signedIn
          ? 'Bitte melde dich an, um API-Anfragen auszuführen. Der Katalog bleibt schreibgeschützt lesbar.'
          : interactive
            ? 'Anfragen verwenden deine aktuellen Rechte und können echte Daten ändern.'
            : 'Anfragen sind deaktiviert. Du kannst den Katalog durchsuchen und Anfragen bei Bedarf aktivieren.'
      "
    />
    <UButton
      type="button"
      color="primary"
      :variant="authorized ? 'soft' : 'solid'"
      class="rounded-full"
      :aria-pressed="authorized"
      :disabled="!signedIn"
      @click="$emit('toggle-auth')"
    >
      {{ authorized ? 'Anfragen deaktivieren' : 'Mit meinem Konto autorisieren' }}
    </UButton>
  </div>
  <UAlert
    v-else
    role="status"
    color="info"
    variant="soft"
    description="Nur Leseansicht: In dieser Ansicht werden keine API-Anfragen an das Backend ausgeführt."
  />
</template>
