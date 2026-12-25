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
      <UProgress
        v-if="complete !== undefined && complete + commitCount > 0"
        :model-value="complete"
        :max="complete + commitCount"
        color="primary"
        size="sm"
        aria-label="Importfortschritt"
      />
      <UProgress
        v-else-if="busy && hasPlan"
        :model-value="null"
        animation="carousel"
        color="primary"
        size="sm"
        aria-label="Import läuft"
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
