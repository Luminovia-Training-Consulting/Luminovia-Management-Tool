<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'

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
  <Card class="space-y-3">
    <progress
      v-if="complete !== undefined && complete + commitCount > 0"
      :value="complete"
      :max="complete + commitCount"
      aria-label="Importfortschritt"
      class="h-2 w-full appearance-none overflow-hidden rounded-full bg-secondary accent-primary [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-secondary [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
    />
    <progress
      v-else-if="busy && hasPlan"
      aria-label="Import läuft"
      class="h-2 w-full appearance-none overflow-hidden rounded-full bg-secondary accent-primary [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-secondary [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
    />
    <Checkbox v-if="committing && commitCount" v-model="approved" :disabled="busy"
      >Ich bestätige die ausgewählten Veröffentlichungen, Anfragen und verbindlichen Zuweisungen.</Checkbox
    >
    <div class="flex flex-wrap gap-2">
      <Button v-if="commitCount" :disabled="busy || (committing && !approved)" @click="$emit('apply')">{{
        hasPlan
          ? 'Fehlgeschlagene wiederholen'
          : commitCount === 1
            ? '1 Eintrag importieren'
            : commitCount + ' Einträge importieren'
      }}</Button>
      <Button :disabled="busy" variant="outline" @click="$emit('reset')">Neue Auswahl</Button>
    </div>
  </Card>
</template>
