<script setup lang="ts">
import type { Company } from '~/lib/company-directory'

defineProps<{
  confirmSingleBlock?: Company
  confirmBulk: 'block' | 'unblock' | null
  selectedCount: number
  blocking: boolean
  bulkBusy: boolean
}>()

const emit = defineEmits<{
  cancelSingle: []
  confirmSingle: []
  cancelBulk: []
  confirmBulk: []
}>()
</script>

<template>
  <UModal
    :open="!!confirmSingleBlock"
    :dismissible="!blocking"
    :title="confirmSingleBlock?.archived_at ? 'Unternehmen entsperren' : 'Unternehmen sperren'"
    :description="confirmSingleBlock?.name ?? 'Unternehmensstatus ändern.'"
    :ui="{
      content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
      footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
    }"
    @update:open="!$event && !blocking && emit('cancelSingle')"
  >
    <template #body>
      <p v-if="confirmSingleBlock" class="text-sm text-muted">
        {{
          confirmSingleBlock.archived_at
            ? `${confirmSingleBlock.name} wieder freigeben?`
            : 'Gesperrte Unternehmen bleiben im Verzeichnis sichtbar, sind jedoch für Buchungen und Self-Service deaktiviert.'
        }}
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="blocking"
          @click="emit('cancelSingle')"
        >
          Abbrechen
        </UButton>
        <UButton
          :color="confirmSingleBlock?.archived_at ? 'primary' : 'error'"
          variant="solid"
          class="rounded-full"
          :disabled="blocking"
          @click="emit('confirmSingle')"
        >
          {{ confirmSingleBlock?.archived_at ? 'Entsperrung bestätigen' : 'Sperrung bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
  <UModal
    :open="!!confirmBulk"
    :dismissible="!bulkBusy"
    :title="
      confirmBulk === 'block' ? 'Ausgewählte Unternehmen sperren' : 'Ausgewählte Unternehmen entsperren'
    "
    :description="`${selectedCount} ausgewählte Unternehmen.`"
    :ui="{
      content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
      footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
    }"
    @update:open="!$event && !bulkBusy && emit('cancelBulk')"
  >
    <template #body>
      <p class="text-sm text-muted">
        {{
          confirmBulk === 'block'
            ? 'Gesperrte Unternehmen bleiben im Verzeichnis sichtbar, sind jedoch für Buchungen und Self-Service deaktiviert.'
            : 'Die ausgewählten gesperrten Unternehmen werden wieder freigegeben.'
        }}
      </p>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('cancelBulk')"
        >
          Abbrechen
        </UButton>
        <UButton
          :color="confirmBulk === 'block' ? 'error' : 'primary'"
          variant="solid"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('confirmBulk')"
        >
          {{ confirmBulk === 'block' ? 'Sperren bestätigen' : 'Entsperren bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
