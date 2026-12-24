<script setup lang="ts">
import { computed } from 'vue'
import {
  decisionReady,
  decisionLabels,
  requiresNote,
  requiresReview,
  type AssignmentChange,
  type Decision,
} from '~/lib/assignment-changes'
import type { commandFailure } from '~/lib/review-command'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import ReviewStatus from '~/components/molecules/ReviewStatus.vue'
const props = defineProps<{
  item: AssignmentChange
  action: Decision
  stale: boolean
  busy: boolean
  failure?: ReturnType<typeof commandFailure>
}>()
defineEmits<{ close: []; save: []; refresh: [] }>()
const note = defineModel<string>('note', { required: true })
const consent = defineModel<boolean>('consent', { required: true })
const locked = computed(
  () => props.busy || props.stale || !!(props.failure && props.failure.key !== 'invalid'),
)
const valid = computed(() => decisionReady(props.item, props.action, note.value, consent.value))
</script>
<template>
  <UModal
    open
    :title="decisionLabels[action]"
    :description="item.original.title"
    :dismissible="!busy"
    :ui="{ content: 'max-h-[92dvh] w-[min(40rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="
      (open) => {
        if (!open && !busy) $emit('close')
      }
    "
  >
    <template #body>
      <div class="grid gap-4">
        <p class="whitespace-pre-wrap wrap-anywhere">{{ item.reason }}</p>
        <p v-if="stale" role="alert">
          Diese Version wurde inzwischen geändert. Prüfe den aktuellen Stand erneut.
        </p>
        <p v-if="action === 'apply_direct_correction'" class="text-danger">
          Die Korrektur wird sofort ohne eine weitere Zustimmungsrunde übernommen.
        </p>
        <p v-if="item.retired_session">Die ausgewählte Unterrichtseinheit entfällt.</p>
        <FieldLabel
          :label="requiresNote(action) ? 'Begründung' : 'Anmerkung (optional)'"
          :hint="requiresNote(action) ? 'Mindestens fünf Zeichen.' : undefined"
        >
          <UTextarea v-model="note" :disabled="locked" maxlength="2000" />
        </FieldLabel>
        <UCheckbox
          v-if="requiresReview(item, action)"
          :model-value="consent"
          :disabled="locked"
          label="Ich habe die Änderungen geprüft und bestätige diese Entscheidung."
          @update:model-value="consent = $event === true"
        />
        <ReviewStatus :failure="failure" :busy="busy" @reload="$emit('refresh')" />
      </div>
    </template>
    <template #footer
      ><div class="flex flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('close')"
          >Abbrechen</UButton
        >
        <UButton
          v-if="stale"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('refresh')"
          >Aktualisieren</UButton
        >
        <UButton
          v-else
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="!valid || busy || (locked && failure?.key !== 'uncertain')"
          @click="$emit('save')"
          >{{ failure?.key === 'uncertain' ? 'Erneut versuchen' : decisionLabels[action] }}</UButton
        >
      </div></template
    >
  </UModal>
</template>
