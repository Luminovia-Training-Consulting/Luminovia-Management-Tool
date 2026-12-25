<script setup lang="ts">
import type { AssignmentDecisionDialogState } from '~/composables/changes/useAssignmentChanges'

defineProps<{
  dialog: AssignmentDecisionDialogState | null
  busy: boolean
}>()

const emit = defineEmits<{
  'update:dialog': [value: AssignmentDecisionDialogState | null]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="!!dialog"
    :dismissible="!busy"
    :title="dialog?.action === 'approve' ? 'Änderungen genehmigen / zustimmen' : 'Änderungen ablehnen'"
    :description="`${dialog?.targets.length ?? 0} ausgewählte Einträge.`"
    :ui="{
      content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
      footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
    }"
    @update:open="!$event && !busy && emit('update:dialog', null)"
  >
    <template #body>
      <div v-if="dialog" class="grid gap-3 text-sm">
        <UAlert v-if="dialog.error" color="error" variant="subtle" role="alert" :description="dialog.error" />
        <ul
          class="max-h-40 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="detail in dialog.targets" :key="detail.id" class="truncate">
            {{ detail.original.title }}
          </li>
        </ul>
        <label class="grid gap-1">
          {{ dialog.action === 'reject' ? 'Begründung (mindestens 5 Zeichen)' : 'Optionale Anmerkung' }}
          <UTextarea
            :model-value="dialog.note"
            :rows="3"
            maxlength="2000"
            :disabled="busy"
            placeholder="Kurze Begründung oder Notiz …"
            class="w-full"
            @update:model-value="emit('update:dialog', { ...dialog, note: String($event ?? ''), error: '' })"
          />
        </label>
        <UCheckbox
          v-if="dialog.action === 'approve'"
          :model-value="dialog.consent"
          :disabled="busy"
          label="Ich habe die ausgewählten Änderungen geprüft und stimme verbindlich zu."
          @update:model-value="emit('update:dialog', { ...dialog, consent: $event === true, error: '' })"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="ghost" :disabled="busy" @click="emit('update:dialog', null)"
          >Abbrechen</UButton
        >
        <UButton
          v-if="dialog"
          :color="dialog.action === 'reject' ? 'error' : 'primary'"
          variant="solid"
          :disabled="
            busy ||
            (dialog.action === 'reject' && Array.from(dialog.note.trim()).length < 5) ||
            (dialog.action === 'approve' && !dialog.consent)
          "
          @click="emit('confirm')"
        >
          {{
            dialog.action === 'reject'
              ? `${dialog.targets.length} ablehnen`
              : `${dialog.targets.length} bestätigen`
          }}
        </UButton>
      </div>
    </template>
  </UModal>
</template>
