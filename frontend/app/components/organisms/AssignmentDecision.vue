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
import Dialog from '~/components/ui/Dialog.vue'
import ReviewStatus from '~/components/molecules/ReviewStatus.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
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
  <Dialog
    open
    :title="decisionLabels[action]"
    :description="item.original.title"
    class="max-h-[92dvh] w-[min(40rem,calc(100%-2rem))]"
    @update:open="
      (open) => {
        if (!open && !busy) $emit('close')
      }
    "
  >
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
        <Textarea v-model="note" :disabled="locked" maxlength="2000" />
      </FieldLabel>
      <Checkbox v-if="requiresReview(item, action)" v-model="consent" :disabled="locked"
        >Ich habe die Änderungen geprüft und bestätige diese Entscheidung.</Checkbox
      >
      <ReviewStatus :failure="failure" :busy="busy" @reload="$emit('refresh')" />
    </div>
    <template #footer
      ><div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" shape="pill" :disabled="busy" @click="$emit('close')">Abbrechen</Button>
        <Button v-if="stale" shape="pill" :disabled="busy" @click="$emit('refresh')">Aktualisieren</Button>
        <Button
          v-else
          shape="pill"
          :disabled="!valid || busy || (locked && failure?.key !== 'uncertain')"
          @click="$emit('save')"
          >{{ failure?.key === 'uncertain' ? 'Erneut versuchen' : decisionLabels[action] }}</Button
        >
      </div></template
    >
  </Dialog>
</template>
