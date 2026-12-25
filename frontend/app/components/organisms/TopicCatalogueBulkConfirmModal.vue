<script setup lang="ts">
import type { TopicBulkAction } from '~/composables/topics/useTopicCatalogue'

defineProps<{
  mode: Exclude<TopicBulkAction, null>
  activeCount: number
  archivedCount: number
  busy: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="true"
    :dismissible="!busy"
    :close="!busy"
    :title="mode === 'archive' ? 'Ausgewählte Themen archivieren' : 'Ausgewählte Themen wiederherstellen'"
    :description="
      mode === 'archive' ? `${activeCount} aktive Einträge.` : `${archivedCount} archivierte Einträge.`
    "
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <p class="text-sm text-muted">
        {{
          mode === 'archive'
            ? 'Die ausgewählten aktiven Einträge werden archiviert. Bestehende Verknüpfungen bleiben erhalten.'
            : 'Die ausgewählten archivierten Einträge werden wieder aktiviert.'
        }}
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirm')"
        >
          {{ mode === 'archive' ? 'Archivieren bestätigen' : 'Wiederherstellen bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
