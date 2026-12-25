<script setup lang="ts">
const open = defineModel<boolean>('open', { required: true })
const confirmed = defineModel<boolean>('confirmed', { required: true })

defineProps<{
  clearing: boolean
  error: string
}>()

const emit = defineEmits<{
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!clearing"
    :close="!clearing"
    title="Protokoll bereinigen?"
    description="Entfernt die angezeigten Einträge aus der Verwaltungsaktivitätsansicht."
    @update:open="!clearing && (open = $event)"
  >
    <template #body>
      <div class="grid gap-3">
        <UAlert
          color="warning"
          variant="subtle"
          role="status"
          description="Diese Aktion leert die Einträge des Verwaltungsprotokolls. Das zugrunde liegende Audit-Protokoll bleibt vollständig erhalten."
        />
        <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
        <UCheckbox
          :model-value="confirmed"
          :disabled="clearing"
          label="Ich bestätige, dass die Einträge im Verwaltungsprotokoll bereinigt werden sollen."
          @update:model-value="confirmed = $event === true"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="clearing"
          @click="open = false"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="clearing || !confirmed"
          @click="emit('confirm')"
        >
          {{ clearing ? 'Bereinigt…' : 'Jetzt bereinigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
