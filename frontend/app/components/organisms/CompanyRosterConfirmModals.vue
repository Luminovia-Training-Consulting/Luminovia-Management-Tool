<script setup lang="ts">
import type { RosterBulkAction } from '~/composables/company/useCompanyRoster'

defineProps<{
  companyName: string
  confirmBulkRemovePool: boolean
  selectedMemberCount: number
  confirmBulk: RosterBulkAction
  selectedBlockCount: number
  busy: boolean
}>()

const emit = defineEmits<{
  closeRemovePool: []
  confirmRemovePool: []
  closeBulkRestriction: []
  confirmBulkRestriction: []
}>()
</script>

<template>
  <UModal
    :open="confirmBulkRemovePool"
    title="Ausgewählte Lehrkräfte aus Pool entfernen"
    :description="`${selectedMemberCount} ausgewählte Lehrkräfte aus ${companyName}.`"
    @update:open="!$event && !busy && emit('closeRemovePool')"
  >
    <template #body>
      <p class="text-sm text-muted">
        Die Pool-Zuordnung der ausgewählten Lehrkräfte für {{ companyName }} wird aufgehoben.
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('closeRemovePool')"
        >
          Abbrechen
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirmRemovePool')"
        >
          Entfernen bestätigen
        </UButton>
      </div>
    </template>
  </UModal>
  <UModal
    :open="!!confirmBulk"
    :title="confirmBulk === 'block' ? 'Ausgewählte Lehrkräfte sperren' : 'Ausgewählte Lehrkräfte freigeben'"
    :description="`${selectedBlockCount} ausgewählte Lehrkräfte für ${companyName}.`"
    @update:open="!$event && !busy && emit('closeBulkRestriction')"
  >
    <template #body>
      <p v-if="confirmBulk" class="text-sm text-muted">
        {{
          confirmBulk === 'block'
            ? 'Gesperrte Lehrkräfte verlieren den Zugriff auf Kurse dieses Unternehmens und können nicht neu zugewiesen werden.'
            : 'Die ausgewählten gesperrten Lehrkräfte werden für dieses Unternehmen wieder freigegeben.'
        }}
      </p>
    </template>
    <template #footer>
      <div v-if="confirmBulk" class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('closeBulkRestriction')"
        >
          Abbrechen
        </UButton>
        <UButton
          :color="confirmBulk === 'block' ? 'error' : 'primary'"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirmBulkRestriction')"
        >
          {{ confirmBulk === 'block' ? 'Sperren bestätigen' : 'Freigeben bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
