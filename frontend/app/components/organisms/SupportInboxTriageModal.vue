<script setup lang="ts">
import type { SupportInboxItem } from '~/composables/support/useSupportInbox'
import type { PortalSelectItem } from '~/lib/select-items'
import { states, supportReasonPresets } from '~/lib/support'

defineProps<{
  target: SupportInboxItem | undefined
  triageStatus: keyof typeof states
  triageReason: string
  triageStatusItems: readonly PortalSelectItem[]
  isOverride: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  close: []
  'update:triageStatus': [value: keyof typeof states]
  'update:triageReason': [value: string]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="Boolean(target)"
    :dismissible="!busy"
    :close="!busy"
    :title="target ? 'Status ändern: ' + target.title : 'Status ändern'"
    :description="
      target ? `Aktueller Status: ${states[target.status]} · Version ${target.version}` : undefined
    "
    @update:open="(value: boolean) => !value && emit('close')"
  >
    <template #body>
      <div v-if="target" class="grid gap-3 text-sm">
        <label class="grid gap-1 font-medium">
          Zielstatus
          <USelect
            :model-value="triageStatus"
            :items="[...triageStatusItems]"
            value-key="value"
            label-key="label"
            :disabled="busy"
            class="w-full"
            @update:model-value="
              emit('update:triageStatus', String($event ?? 'in_progress') as keyof typeof states)
            "
          />
        </label>
        <UAlert
          v-if="isOverride"
          color="warning"
          variant="subtle"
          role="status"
          title="Dieser Statuswechsel nutzt die Admin-Überschreibung und überspringt Zwischenschritte."
        />
        <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Begründungsvorlagen">
          <span class="text-xs font-medium text-muted">Vorlagen:</span>
          <UButton
            v-for="preset in supportReasonPresets"
            :key="preset"
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="min-h-0 h-auto rounded-full px-2.5 py-1 text-xs"
            :disabled="busy"
            @click="emit('update:triageReason', preset)"
          >
            {{ preset }}
          </UButton>
        </div>
        <label class="grid gap-1 font-medium">
          Begründung
          <UTextarea
            :model-value="triageReason"
            maxlength="2000"
            :disabled="busy"
            class="w-full"
            @update:model-value="emit('update:triageReason', String($event ?? ''))"
          />
        </label>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton type="button" color="neutral" variant="outline" :disabled="busy" @click="emit('close')">
          Abbrechen
        </UButton>
        <UButton
          type="button"
          color="primary"
          variant="solid"
          :disabled="busy || !triageReason.trim()"
          @click="emit('confirm')"
        >
          Status speichern
        </UButton>
      </div>
    </template>
  </UModal>
</template>
