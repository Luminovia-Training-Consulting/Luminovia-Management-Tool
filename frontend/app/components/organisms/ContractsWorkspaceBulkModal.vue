<script setup lang="ts">
defineProps<{
  mode: 'activate' | 'deactivate' | 'acknowledge'
  busy: boolean
  eligibleActivateCount: number
  eligibleAcknowledgeCount: number
  eligibleDeactivateCount: number
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>
<template>
  <UModal
    :open="true"
    :title="
      mode === 'activate'
        ? 'Ausgewählte Verträge aktivieren'
        : mode === 'acknowledge'
          ? 'Empfang gesammelt bestätigen'
          : 'Ausgewählte Verträge beenden'
    "
    :description="
      mode === 'activate'
        ? `${eligibleActivateCount} aktivierbare Verträge.`
        : mode === 'acknowledge'
          ? `${eligibleAcknowledgeCount} unbestätigte eigene Verträge.`
          : `${eligibleDeactivateCount} aktive Verträge.`
    "
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <p class="text-sm text-muted-foreground">
        {{
          mode === 'activate'
            ? 'Nicht abgelaufene inaktive Verträge in der Auswahl werden aktiviert.'
            : mode === 'acknowledge'
              ? 'Der Empfang der ausgewählten eigenen Vertragsversionen wird bestätigt.'
              : 'Die ausgewählten aktiven Verträge werden auf „Abgelaufen“ gesetzt.'
        }}
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton
          :color="mode === 'deactivate' ? 'error' : 'primary'"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirm')"
        >
          {{
            mode === 'activate'
              ? 'Aktivieren bestätigen'
              : mode === 'acknowledge'
                ? 'Empfang bestätigen'
                : 'Beenden bestätigen'
          }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
