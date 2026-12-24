<script setup lang="ts">
import { portalCardClass } from '~/lib/tones'

defineProps<{
  committing: boolean
  commitCount: number
  complete?: number
  busy: boolean
  hasPlan: boolean
}>()

const approved = defineModel<boolean>('approved', { required: true })

defineEmits<{
  apply: []
  reset: []
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'mint' })">
    <div class="space-y-3">
      <progress
        v-if="complete !== undefined && complete + commitCount > 0"
        :value="complete"
        :max="complete + commitCount"
        aria-label="Importfortschritt"
        class="h-2 w-full appearance-none overflow-hidden rounded-full bg-secondary [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-secondary [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
      />
      <progress
        v-else-if="busy && hasPlan"
        aria-label="Import läuft"
        class="h-2 w-full appearance-none overflow-hidden rounded-full bg-secondary [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-secondary [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
      />
      <UCheckbox
        v-if="committing && commitCount"
        :model-value="approved"
        :disabled="busy"
        label="Ich bestätige die ausgewählten Veröffentlichungen, Anfragen und verbindlichen Zuweisungen."
        @update:model-value="approved = $event === true"
      />
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="commitCount"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy || (committing && !approved)"
          @click="$emit('apply')"
          >{{
            hasPlan
              ? 'Fehlgeschlagene wiederholen'
              : commitCount === 1
                ? '1 Eintrag importieren'
                : commitCount + ' Einträge importieren'
          }}</UButton
        >
        <UButton
          :disabled="busy"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="$emit('reset')"
          >Neue Auswahl</UButton
        >
      </div>
    </div>
  </UCard>
</template>
