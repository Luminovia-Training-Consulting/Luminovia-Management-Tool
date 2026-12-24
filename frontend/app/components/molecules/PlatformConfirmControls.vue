<script setup lang="ts">
import type { TemplateReceipt } from '~/lib/template-removal'

defineProps<{
  writable: boolean
  deleting: boolean
  canConfirm: boolean
  confirmable: boolean
  busy: boolean
  applying: boolean
  deletion?: TemplateReceipt
}>()

const confirmation = defineModel<string>('confirmation', { required: true })

defineEmits<{
  apply: []
  resume: []
}>()
</script>

<template>
  <div v-if="writable" class="grid gap-3 border-t border-hairline pt-4">
    <label v-if="deleting" class="grid gap-2 text-sm text-danger"
      >Vorlage endgültig löschen. Prüfe die Abhängigkeiten und gib DELETE ein.
      <UInput v-model="confirmation" :disabled="busy || !canConfirm" autocomplete="off" class="w-full"
    /></label>
    <UButton
      :color="deleting ? 'error' : 'primary'"
      variant="solid"
      :disabled="busy || !confirmable"
      @click="$emit('apply')"
      >{{
        applying
          ? 'Wird gespeichert …'
          : deleting
            ? 'Vorlage endgültig löschen'
            : 'Geprüfte Änderungen speichern'
      }}</UButton
    >
  </div>
  <div v-if="deletion" class="grid gap-2" role="status">
    <p>
      {{
        deletion.status === 'completed'
          ? 'Vorlage entfernt.'
          : 'Die Löschung wurde noch nicht vollständig bestätigt.'
      }}
    </p>
    <UButton
      v-if="deletion.status !== 'completed'"
      :disabled="busy"
      color="neutral"
      variant="outline"
      @click="$emit('resume')"
      >Löschstatus prüfen</UButton
    >
  </div>
</template>
