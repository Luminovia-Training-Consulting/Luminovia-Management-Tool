<script setup lang="ts">
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'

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
    <Alert :tone="interactive ? 'warning' : 'info'" class="min-w-0 flex-1">
      <template v-if="!signedIn">
        Bitte melde dich an, um API-Anfragen auszuführen. Der Katalog bleibt schreibgeschützt lesbar.
      </template>
      <template v-else-if="interactive">
        Anfragen verwenden deine aktuellen Rechte und können echte Daten ändern.
      </template>
      <template v-else>
        Anfragen sind deaktiviert. Du kannst den Katalog durchsuchen und Anfragen bei Bedarf aktivieren.
      </template>
    </Alert>
    <Button
      :variant="authorized ? 'tinted' : 'default'"
      shape="pill"
      :aria-pressed="authorized"
      :disabled="!signedIn"
      @click="$emit('toggle-auth')"
    >
      {{ authorized ? 'Anfragen deaktivieren' : 'Mit meinem Konto autorisieren' }}
    </Button>
  </div>
  <Alert v-else tone="info">
    Nur Leseansicht: In dieser Ansicht werden keine API-Anfragen an das Backend ausgeführt.
  </Alert>
</template>
