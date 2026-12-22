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
  <Card accent="mint" class="space-y-3 rounded-2xl">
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
    <Checkbox v-if="committing && commitCount" v-model="approved" :disabled="busy"
      >Ich bestätige die ausgewählten Veröffentlichungen, Anfragen und verbindlichen Zuweisungen.</Checkbox
    >
    <div class="flex flex-wrap gap-2">
      <Button
        v-if="commitCount"
        shape="pill"
        :disabled="busy || (committing && !approved)"
        @click="$emit('apply')"
        >{{
          hasPlan
            ? 'Fehlgeschlagene wiederholen'
            : commitCount === 1
              ? '1 Eintrag importieren'
              : commitCount + ' Einträge importieren'
        }}</Button
      >
      <Button :disabled="busy" variant="outline" shape="pill" @click="$emit('reset')">Neue Auswahl</Button>
    </div>
  </Card>
</template>
