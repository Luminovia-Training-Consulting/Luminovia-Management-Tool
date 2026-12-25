<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import {
  formatRemainingTime,
  type TextExamAttempt,
  type TextExamPaper,
  type TextExamReview,
} from '~/lib/course-exams'
import { dateTime } from '../../../shared/courses/dates'

const props = defineProps<{
  paper: TextExamPaper
  attempt: TextExamAttempt | null
  review: TextExamReview | null
  zone: string
  serverNowMs: number
  busy: boolean
  disabled: boolean
}>()

const emit = defineEmits<{
  saveDraft: [payload: { revision: number; expected: number; answers: string[] }]
  submit: [payload: { revision: number; expected: number; answers: string[] }]
}>()

const draft = shallowRef<{ paper: number; revision: number; answers: string[] }>()
const confirmOpen = ref(false)

const revision = computed(() => props.attempt?.revision ?? 0)
const submitted = computed(() => props.attempt?.submitted_at ?? null)
const closed = computed(() => props.serverNowMs >= Date.parse(props.paper.deadline))
const remaining = computed(() => formatRemainingTime(props.paper.deadline, props.serverNowMs))
const savedAnswers = computed(() => props.attempt?.answers ?? props.paper.questions?.map(() => '') ?? [])
const answers = computed(() => draft.value?.answers ?? savedAnswers.value)
const dirty = computed(() => Boolean(!submitted.value && !closed.value && draft.value))
const conflict = computed(() => dirty.value && draft.value?.revision !== revision.value)
const canSubmit = computed(
  () =>
    !props.disabled &&
    !props.busy &&
    !conflict.value &&
    !submitted.value &&
    !closed.value &&
    answers.value.every((item) => item.trim().length > 0),
)

watch([() => props.paper.revision, () => submitted.value], () => {
  if (draft.value && (draft.value.paper !== props.paper.revision || submitted.value)) {
    draft.value = undefined
  }
})

function updateAnswer(index: number, value: string | number) {
  const updated = [...answers.value]
  updated[index] = String(value ?? '')
  draft.value = {
    paper: props.paper.revision,
    revision: draft.value?.revision ?? revision.value,
    answers: updated,
  }
}

function saveDraft() {
  if (props.disabled || props.busy || conflict.value) return
  const expected = draft.value?.revision ?? revision.value
  emit('saveDraft', { revision: props.paper.revision, expected, answers: [...answers.value] })
  draft.value = undefined
}

function confirmSubmit() {
  confirmOpen.value = false
  if (!canSubmit.value) return
  const expected = draft.value?.revision ?? revision.value
  emit('submit', { revision: props.paper.revision, expected, answers: [...answers.value] })
  draft.value = undefined
}
</script>

<template>
  <p v-if="!paper.questions" class="text-sm text-muted">
    Die Aufgaben sind verfügbar, sobald die Prüfung öffnet.
  </p>
  <div v-else class="grid min-w-0 gap-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p role="status" class="font-medium">
        {{
          submitted
            ? `Abgegeben am ${dateTime(submitted, 'de-DE', zone)}`
            : closed
              ? 'Die Abgabefrist ist abgelaufen.'
              : 'Gespeicherte Entwürfe gelten als offen, bis du sie verbindlich abgibst.'
        }}
      </p>
      <UBadge
        v-if="!submitted && !closed"
        :color="remaining.minutes <= 10 ? 'warning' : 'info'"
        variant="subtle"
      >
        {{ remaining.label }}
      </UBadge>
    </div>

    <UAlert
      v-if="dirty && !conflict"
      color="warning"
      variant="subtle"
      description="Du hast ungespeicherte Antworten. Speichere den Entwurf, bevor du die Seite verlässt."
    />
    <UAlert v-if="conflict" color="error" variant="soft" role="alert">
      <template #description>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span>Die gespeicherten Antworten wurden geändert. Deine Eingaben bleiben sichtbar.</span>
          <UButton color="neutral" variant="outline" size="xs" @click="draft = undefined">
            Gespeicherte Antworten laden
          </UButton>
        </div>
      </template>
    </UAlert>

    <div
      v-for="(question, index) in paper.questions"
      :key="index"
      class="grid gap-2 rounded-xl border border-hairline bg-surface-muted/35 p-3"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="font-semibold">Aufgabe {{ index + 1 }}</span>
        <UBadge color="neutral" variant="outline">Maximal {{ question.max_points }} Punkte</UBadge>
      </div>
      <p class="whitespace-pre-wrap">{{ question.prompt }}</p>
      <UFormField :label="`Antwort zu Aufgabe ${index + 1}`">
        <UTextarea
          :model-value="answers[index] ?? ''"
          :rows="4"
          maxlength="4000"
          class="w-full"
          :readonly="Boolean(submitted) || closed || disabled"
          @update:model-value="(val) => updateAnswer(index, val)"
        />
      </UFormField>
    </div>

    <div v-if="!submitted && !closed" class="flex flex-wrap gap-2">
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-save"
        class="rounded-full"
        :loading="busy"
        :disabled="disabled || busy || conflict"
        @click="saveDraft"
      >
        Entwurf speichern
      </UButton>
      <UButton
        color="primary"
        variant="solid"
        icon="i-lucide-send"
        class="rounded-full"
        :disabled="!canSubmit"
        @click="confirmOpen = true"
      >
        Prüfung abgeben
      </UButton>
    </div>

    <UCard v-if="submitted && review" variant="subtle" :ui="{ body: 'grid gap-2 p-3 text-sm' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="font-semibold">{{ review.passed ? 'Bestanden' : 'Nicht bestanden' }}</span>
        <UBadge :color="review.passed ? 'success' : 'error'" variant="subtle">
          {{ review.score }} / {{ review.max_points }} Punkte
        </UBadge>
      </div>
      <ul class="grid gap-1 text-xs text-muted">
        <li v-for="(points, idx) in review.points" :key="idx">Aufgabe {{ idx + 1 }}: {{ points }} Punkte</li>
      </ul>
      <p v-if="review.feedback" class="whitespace-pre-wrap">{{ review.feedback }}</p>
    </UCard>
    <p v-else-if="submitted" class="text-xs text-muted">
      Deine Abgabe wartet auf die Freigabe der Bewertung.
    </p>

    <UModal
      v-model:open="confirmOpen"
      title="Prüfung verbindlich abgeben"
      description="Nach der Abgabe können deine Antworten nicht mehr verändert werden."
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="confirmOpen = false">Abbrechen</UButton>
          <UButton
            color="primary"
            variant="solid"
            :loading="busy"
            :disabled="!canSubmit"
            @click="confirmSubmit"
          >
            Abgeben
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
