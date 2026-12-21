<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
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
      <Input v-model="confirmation" :disabled="busy || !canConfirm" autocomplete="off"
    /></label>
    <Button
      :variant="deleting ? 'destructive' : 'default'"
      :disabled="busy || !confirmable"
      @click="$emit('apply')"
      >{{
        applying
          ? 'Wird gespeichert …'
          : deleting
            ? 'Vorlage endgültig löschen'
            : 'Geprüfte Änderungen speichern'
      }}</Button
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
    <Button
      v-if="deletion.status !== 'completed'"
      :disabled="busy"
      variant="outline"
      @click="$emit('resume')"
      >Löschstatus prüfen</Button
    >
  </div>
</template>
