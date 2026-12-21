<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'

defineProps<{
  committing: boolean
  commitCount: number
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
    <Checkbox v-if="committing && commitCount" v-model="approved" :disabled="busy"
      >Ich bestätige die ausgewählten Veröffentlichungen, Anfragen und verbindlichen
      Zuweisungen.</Checkbox
    >
    <div class="flex flex-wrap gap-2">
      <Button v-if="commitCount" :disabled="busy || (committing && !approved)" @click="$emit('apply')">{{
        hasPlan
          ? 'Offene Einträge erneut versuchen'
          : commitCount === 1
            ? '1 Eintrag importieren'
            : commitCount + ' Einträge importieren'
      }}</Button>
      <Button :disabled="busy" variant="outline" @click="$emit('reset')">Neue Auswahl</Button>
    </div>
  </Card>
</template>
