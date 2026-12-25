<script setup lang="ts">
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

defineProps<{
  bulkMode: 'assign' | 'status' | 'note' | null
  selectedCount: number
  bulkBusy: boolean
  bulkError: string
  bulkAssignee: string
  bulkStatus: string
  bulkReason: string
  bulkNote: string
  bulkAssigneeItems: PortalSelectItem[]
  bulkStatusItems: PortalSelectItem[]
  commonNextStatuses: readonly string[]
}>()

const emit = defineEmits<{
  close: []
  submit: []
  'update:bulkAssignee': [value: string]
  'update:bulkStatus': [value: string]
  'update:bulkReason': [value: string]
  'update:bulkNote': [value: string]
}>()
</script>

<template>
  <UModal
    :open="!!bulkMode"
    :title="
      bulkMode === 'assign'
        ? 'Zuständigkeit für Auswahl setzen'
        : bulkMode === 'note'
          ? 'Notiz für Auswahl ergänzen'
          : 'Status für Auswahl ändern'
    "
    :description="`${selectedCount} ausgewählte Anfragen.`"
    :dismissible="!bulkBusy"
    @update:open="!$event && !bulkBusy && emit('close')"
  >
    <template #body>
      <form class="grid gap-3 text-sm" @submit.prevent="emit('submit')">
        <template v-if="bulkMode === 'assign'">
          <label for="bulk-enquiry-assignee" class="text-sm font-medium leading-none"
            >Zuständige Person</label
          >
          <USelect
            id="bulk-enquiry-assignee"
            :model-value="toSelectValue(bulkAssignee)"
            :items="bulkAssigneeItems"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="emit('update:bulkAssignee', fromSelectValue($event))"
          />
        </template>
        <template v-else-if="bulkMode === 'note'">
          <div class="grid gap-1.5">
            <label for="bulk-enquiry-note" class="text-sm font-medium leading-none">Interne Notiz</label>
            <UTextarea
              id="bulk-enquiry-note"
              :model-value="bulkNote"
              :rows="4"
              maxlength="4000"
              required
              :disabled="bulkBusy"
              class="w-full"
              @update:model-value="emit('update:bulkNote', String($event ?? ''))"
            />
          </div>
        </template>
        <template v-else>
          <UAlert
            v-if="!commonNextStatuses.length"
            color="warning"
            variant="soft"
            role="status"
            description="Die ausgewählten Anfragen haben keinen gemeinsamen gültigen Zielstatus. Bitte wähle Anfragen mit kompatiblem Status."
          />
          <template v-else>
            <div class="grid gap-1.5">
              <label for="bulk-enquiry-status" class="text-sm font-medium leading-none">Zielstatus</label>
              <USelect
                id="bulk-enquiry-status"
                :model-value="toSelectValue(bulkStatus)"
                :items="bulkStatusItems"
                value-key="value"
                label-key="label"
                required
                :disabled="bulkBusy"
                class="w-full"
                @update:model-value="emit('update:bulkStatus', fromSelectValue($event))"
              />
            </div>
            <div class="grid gap-1.5">
              <label for="bulk-enquiry-reason" class="text-sm font-medium leading-none">Begründung</label>
              <UTextarea
                id="bulk-enquiry-reason"
                :model-value="bulkReason"
                :rows="3"
                maxlength="4000"
                required
                :disabled="bulkBusy"
                class="w-full"
                @update:model-value="emit('update:bulkReason', String($event ?? ''))"
              />
            </div>
          </template>
        </template>
        <UAlert v-if="bulkError" color="error" variant="soft" role="alert" :description="bulkError" />
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="bulkBusy"
            @click="emit('close')"
          >
            Abbrechen
          </UButton>
          <UButton
            v-if="bulkMode !== 'status' || commonNextStatuses.length"
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="
              bulkBusy ||
              (bulkMode === 'status' && (!bulkStatus || !bulkReason.trim())) ||
              (bulkMode === 'note' && !bulkNote.trim())
            "
          >
            {{ bulkBusy ? 'Wird gespeichert …' : 'Übernehmen' }}
          </UButton>
        </div>
      </form>
    </template>
  </UModal>
</template>
