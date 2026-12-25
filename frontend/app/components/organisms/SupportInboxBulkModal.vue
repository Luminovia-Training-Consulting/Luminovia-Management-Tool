<script setup lang="ts">
import type { SupportBulkMode } from '~/composables/support/useSupportInbox'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { priorities, states, supportReasonPresets } from '~/lib/support'

defineProps<{
  mode: SupportBulkMode | undefined
  selectedCount: number
  eligibleStatusCount: number
  eligibleReopenCount: number
  bulkStatus: keyof typeof states
  bulkPriority: keyof typeof priorities
  bulkAssignee: string
  bulkReason: string
  bulkConfirmDelete: boolean
  bulkBusy: boolean
  priorityItems: readonly PortalSelectItem[]
  bulkStatusItems: readonly PortalSelectItem[]
  bulkAssigneeItems: readonly PortalSelectItem[]
}>()

const emit = defineEmits<{
  close: []
  'update:bulkStatus': [value: keyof typeof states]
  'update:bulkPriority': [value: keyof typeof priorities]
  'update:bulkAssignee': [value: string]
  'update:bulkReason': [value: string]
  'update:bulkConfirmDelete': [value: boolean]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="!!mode"
    :dismissible="!bulkBusy"
    :close="!bulkBusy"
    :title="
      mode === 'status'
        ? 'Status für Auswahl ändern'
        : mode === 'priority'
          ? 'Priorität für Auswahl ändern'
          : mode === 'assign'
            ? 'Auswahl zuweisen'
            : mode === 'reopen'
              ? 'Ausgewählte Tickets erneut öffnen'
              : 'Ausgewählte Tickets löschen?'
    "
    :description="selectedCount + ' Ticket(s) ausgewählt.'"
    @update:open="(value: boolean) => !value && emit('close')"
  >
    <template #body>
      <div v-if="mode === 'priority'" class="grid gap-3 text-sm">
        <label class="grid gap-1">
          Neue Priorität
          <USelect
            :model-value="bulkPriority"
            :items="[...priorityItems]"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="
              emit('update:bulkPriority', String($event ?? 'normal') as keyof typeof priorities)
            "
          />
        </label>
      </div>
      <div v-else-if="mode === 'assign'" class="grid gap-3 text-sm">
        <label class="grid gap-1">
          Zuständige Person
          <USelect
            :model-value="toSelectValue(bulkAssignee)"
            :items="[...bulkAssigneeItems]"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="emit('update:bulkAssignee', fromSelectValue($event))"
          />
        </label>
      </div>
      <div v-else-if="mode === 'reopen'" class="grid gap-3 text-sm">
        <p class="text-xs text-muted">
          {{ eligibleReopenCount }} von {{ selectedCount }} Ticket(s) sind gelöst oder geschlossen und können
          erneut geöffnet werden.
        </p>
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
            :disabled="bulkBusy"
            @click="emit('update:bulkReason', preset)"
          >
            {{ preset }}
          </UButton>
        </div>
        <label class="grid gap-1">
          Begründung
          <UTextarea
            :model-value="bulkReason"
            maxlength="2000"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="emit('update:bulkReason', String($event ?? ''))"
          />
        </label>
      </div>
      <div v-else-if="mode === 'status'" class="grid gap-3 text-sm">
        <label class="grid gap-1">
          Zielstatus
          <USelect
            :model-value="bulkStatus"
            :items="[...bulkStatusItems]"
            value-key="value"
            label-key="label"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="
              emit('update:bulkStatus', String($event ?? 'in_progress') as keyof typeof states)
            "
          />
        </label>
        <p class="text-xs text-muted">
          {{ eligibleStatusCount }} von {{ selectedCount }} Ticket(s) erlauben diesen Statusübergang.
        </p>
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
            :disabled="bulkBusy"
            @click="emit('update:bulkReason', preset)"
          >
            {{ preset }}
          </UButton>
        </div>
        <label class="grid gap-1">
          Begründung
          <UTextarea
            :model-value="bulkReason"
            maxlength="2000"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="emit('update:bulkReason', String($event ?? ''))"
          />
        </label>
      </div>
      <div v-else-if="mode === 'delete'" class="grid gap-3 text-sm">
        <p class="text-muted">
          Diese Aktion löscht die ausgewählten Tickets dauerhaft. Bitte gib eine Begründung an.
        </p>
        <label class="grid gap-1">
          Begründung (mindestens 5 Zeichen)
          <UTextarea
            :model-value="bulkReason"
            maxlength="2000"
            :disabled="bulkBusy"
            class="w-full"
            @update:model-value="emit('update:bulkReason', String($event ?? ''))"
          />
        </label>
        <UCheckbox
          :model-value="bulkConfirmDelete"
          :disabled="bulkBusy"
          label="Endgültige Löschung bestätigen"
          @update:model-value="emit('update:bulkConfirmDelete', $event === true)"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton type="button" color="neutral" variant="outline" :disabled="bulkBusy" @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton
          type="button"
          :color="mode === 'delete' ? 'error' : 'primary'"
          variant="solid"
          :disabled="
            bulkBusy ||
            (mode === 'status' && (!bulkReason.trim() || !eligibleStatusCount)) ||
            (mode === 'reopen' && (!bulkReason.trim() || !eligibleReopenCount)) ||
            (mode === 'delete' && (bulkReason.trim().length < 5 || !bulkConfirmDelete))
          "
          @click="emit('confirm')"
        >
          {{ mode === 'delete' ? 'Tickets endgültig löschen' : 'Bestätigen' }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
