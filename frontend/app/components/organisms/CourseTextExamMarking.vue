<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import type { GradeImportPreviewRow } from '~/components/organisms/ExamGradeImportModal.vue'
import {
  readTextExamGradeImport,
  textExamGradeHeaders,
  textExamGradeTemplateRows,
  type TextExamImportRow,
  type TextExamPaper,
  type TextExamState,
} from '~/lib/course-exams'
import { dateTime } from '../../../shared/courses/dates'

const ExamGradeImportModal = defineAsyncComponent(
  () => import('~/components/organisms/ExamGradeImportModal.vue'),
)

const props = defineProps<{
  run: string
  state: TextExamState
  paper: TextExamPaper
  learnerId: string
  offset: number
  zone: string
  serverNowMs: number
  busy: boolean
  exporting: boolean
  disabled: boolean
}>()

const emit = defineEmits<{
  selectLearner: [learnerId: string]
  page: [offset: number]
  saveReview: [
    payload: { revision: number; expected: number; learnerId: string; points: number[]; feedback: string },
  ]
  release: [payload: { revision: number; expected: number; learnerId: string }]
  importReviews: [payload: { revision: number; rows: TextExamImportRow[] }]
  exportGrades: [revision: number]
  draftDirtyChange: [dirty: boolean]
}>()

const reviewStateLabels = { ungraded: 'Offen', draft: 'Entwurf', released: 'Freigegeben' } as const
const draftPoints = shallowRef<string[]>()
const draftFeedback = ref<string>()
const draftExpected = ref<number>()
const confirmReleaseOpen = ref(false)
const importOpen = ref(false)
const pendingImportRows = shallowRef<TextExamImportRow[]>([])

const gradingOpen = computed(() => props.serverNowMs >= Date.parse(props.paper.deadline))
const hasDraft = computed(() => draftPoints.value !== undefined || draftFeedback.value !== undefined)
const reviewRevision = computed(() => props.state.review?.revision ?? 0)
const staleDraft = computed(
  () => hasDraft.value && draftExpected.value !== undefined && draftExpected.value !== reviewRevision.value,
)
const savedPoints = computed(() =>
  (props.paper.questions ?? []).map((_, index) => String(props.state.review?.points[index] ?? '')),
)
const savedFeedback = computed(() => props.state.review?.feedback ?? '')
const points = computed(() => draftPoints.value ?? savedPoints.value)
const feedback = computed(() => draftFeedback.value ?? savedFeedback.value)
const maxima = computed(() => (props.paper.questions ?? []).map((q) => q.max_points))
const complete = computed(() =>
  points.value.every((pt, idx) => /^\d+$/.test(pt) && Number(pt) <= (maxima.value[idx] ?? 0)),
)
const totalScore = computed(() => points.value.reduce((sum, pt) => sum + Number(pt || 0), 0))
const totalMax = computed(() => maxima.value.reduce((sum, m) => sum + m, 0))

const learnerItems = computed(() =>
  props.state.submissions.map((candidate) => {
    const duplicate = props.state.submissions.some(
      (other) => other.learner_id !== candidate.learner_id && other.name === candidate.name,
    )
    const suffix = duplicate ? ` · ${candidate.learner_id.slice(0, 8)}` : ''
    return {
      label: `${(candidate.name || 'Teilnehmende Person') + suffix} · ${reviewStateLabels[candidate.review_state]}`,
      value: candidate.learner_id,
    }
  }),
)
const selectedSubmission = computed(() =>
  props.state.submissions.find((item) => item.learner_id === props.learnerId),
)
const nextUngraded = computed(() => {
  const idx = props.state.submissions.findIndex((item) => item.learner_id === props.learnerId)
  return (
    props.state.submissions.slice(idx + 1).find((item) => item.review_state === 'ungraded') ??
    props.state.submissions.slice(0, Math.max(0, idx)).find((item) => item.review_state === 'ungraded')
  )
})
const importRoster = computed(() =>
  props.state.submissions.flatMap(({ learner_id, name, import_draft }) =>
    import_draft ? [{ learner_id, name, draft: import_draft }] : [],
  ),
)

watch(hasDraft, (val) => emit('draftDirtyChange', val))
watch([() => props.paper.revision, () => props.learnerId], () => {
  clearDraft()
})

function clearDraft() {
  draftPoints.value = undefined
  draftFeedback.value = undefined
  draftExpected.value = undefined
}

function updatePoint(index: number, value: string | number) {
  const updated = [...points.value]
  updated[index] = String(value ?? '')
  draftPoints.value = updated
  draftExpected.value = draftExpected.value ?? reviewRevision.value
}

function updateFeedback(value: string | number) {
  draftFeedback.value = String(value ?? '')
  draftExpected.value = draftExpected.value ?? reviewRevision.value
}

function submitReview() {
  if (props.disabled || props.busy || staleDraft.value || !complete.value || !props.learnerId) return
  emit('saveReview', {
    revision: props.paper.revision,
    expected: draftExpected.value ?? reviewRevision.value,
    learnerId: props.learnerId,
    points: points.value.map(Number),
    feedback: feedback.value,
  })
  clearDraft()
}

function confirmRelease() {
  confirmReleaseOpen.value = false
  if (!props.state.review || !props.learnerId || props.state.review.can_release === false) return
  emit('release', {
    revision: props.paper.revision,
    expected: props.state.review.revision,
    learnerId: props.learnerId,
  })
}

async function parseImport(file: File): Promise<GradeImportPreviewRow[]> {
  const changes = await readTextExamGradeImport(
    file,
    props.run,
    props.paper.revision,
    maxima.value,
    importRoster.value,
  )
  pendingImportRows.value = changes.map((entry) => entry.request)
  return changes.map(({ candidate, request }) => ({
    id: candidate.learner_id,
    name: candidate.name,
    before: candidate.draft.points ? candidate.draft.points.join(' / ') : null,
    after: request.points.join(' / '),
  }))
}

async function commitImport(): Promise<number | undefined> {
  if (!pendingImportRows.value.length) return undefined
  emit('importReviews', { revision: props.paper.revision, rows: [...pendingImportRows.value] })
  return pendingImportRows.value.length
}
</script>

<template>
  <section class="grid min-w-0 gap-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h4 class="font-display text-base font-semibold">Abgaben &amp; Korrektur</h4>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="importRoster.length && gradingOpen"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-upload"
          class="rounded-full"
          :disabled="disabled || busy || hasDraft"
          @click="importOpen = true"
        >
          Punkte importieren
        </UButton>
        <UButton
          v-if="paper.published_at"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :loading="exporting"
          :disabled="busy || exporting"
          @click="emit('exportGrades', paper.revision)"
        >
          Noten exportieren (CSV)
        </UButton>
      </div>
    </div>

    <UAlert
      v-if="!gradingOpen"
      color="info"
      variant="subtle"
      description="Die Korrektur beginnt nach Ablauf der regulären Abgabefrist."
    />

    <p v-if="!state.submissions.length" class="text-muted">Noch keine Abgaben vorhanden.</p>
    <div v-else class="flex flex-wrap items-end gap-2">
      <UFormField label="Teilnehmende Person auswählen" class="min-w-60 flex-1">
        <USelect
          :model-value="learnerId || undefined"
          :items="learnerItems"
          value-key="value"
          label-key="label"
          placeholder="Person auswählen"
          class="w-full"
          :disabled="!gradingOpen || busy"
          @update:model-value="(val) => emit('selectLearner', typeof val === 'string' ? val : '')"
        />
      </UFormField>
      <UButton
        v-if="nextUngraded && gradingOpen"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="emit('selectLearner', nextUngraded.learner_id)"
      >
        Nächste offene Abgabe
      </UButton>
    </div>

    <p v-if="selectedSubmission" class="text-xs text-muted">
      Abgegeben am {{ dateTime(selectedSubmission.submitted_at, 'de-DE', zone) }} ·
      {{ reviewStateLabels[selectedSubmission.review_state] }}
    </p>

    <div v-if="offset > 0 || state.has_more" class="flex flex-wrap gap-2">
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        :disabled="offset === 0 || busy"
        @click="emit('page', Math.max(0, offset - 25))"
      >
        Zurück
      </UButton>
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        :disabled="!state.has_more || busy"
        @click="emit('page', offset + 25)"
      >
        Weiter
      </UButton>
    </div>

    <template v-if="learnerId && state.attempt && paper.questions">
      <UAlert v-if="staleDraft" color="error" variant="soft" role="alert">
        <template #description>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span>Die Bewertung wurde zwischenzeitlich geändert.</span>
            <UButton color="neutral" variant="outline" size="xs" @click="clearDraft">
              Gespeicherte Bewertung laden
            </UButton>
          </div>
        </template>
      </UAlert>

      <form class="grid gap-3" @submit.prevent="submitReview">
        <div
          v-for="(question, index) in paper.questions"
          :key="index"
          class="grid gap-2 rounded-xl border border-hairline bg-surface-muted/35 p-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-semibold">Aufgabe {{ index + 1 }}</span>
            <UBadge color="neutral" variant="outline">Max. {{ question.max_points }} Pkt.</UBadge>
          </div>
          <p class="whitespace-pre-wrap">{{ question.prompt }}</p>
          <div class="rounded-lg border border-hairline bg-default p-3 whitespace-pre-wrap">
            {{ state.attempt.answers[index] ?? '' }}
          </div>
          <UFormField :label="`Punkte für Aufgabe ${index + 1}`" class="w-40">
            <UInput
              :model-value="points[index] ?? ''"
              type="number"
              min="0"
              :max="question.max_points"
              required
              :disabled="disabled || busy || staleDraft || !gradingOpen"
              @update:model-value="(val) => updatePoint(index, val)"
            />
          </UFormField>
        </div>

        <UFormField label="Feedback">
          <UTextarea
            :model-value="feedback"
            :rows="4"
            maxlength="4000"
            class="w-full"
            :disabled="disabled || busy || staleDraft || !gradingOpen"
            @update:model-value="updateFeedback"
          />
        </UFormField>

        <p v-if="complete && !staleDraft" role="status" class="text-xs font-medium">
          Ergebnis: {{ totalScore }} / {{ totalMax }} Punkte ·
          {{ totalScore * 100 >= totalMax * paper.pass_percent ? 'Bestanden' : 'Nicht bestanden' }}
        </p>

        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="neutral"
            variant="soft"
            class="rounded-full"
            :loading="busy"
            :disabled="disabled || busy || staleDraft || !hasDraft || !complete || !gradingOpen"
          >
            Bewertung speichern
          </UButton>
          <UButton
            v-if="state.review && !state.review.released_at && !hasDraft"
            type="button"
            color="primary"
            variant="solid"
            icon="i-lucide-send"
            class="rounded-full"
            :disabled="disabled || busy || state.review.can_release === false || !gradingOpen"
            @click="confirmReleaseOpen = true"
          >
            Bewertung freigeben
          </UButton>
        </div>
        <p
          v-if="state.review && !state.review.released_at && !hasDraft && state.review.can_release === false"
          class="text-xs text-muted"
        >
          Eine zweite Lehrkraft muss diese Bewertung freigeben.
        </p>
      </form>
    </template>

    <UModal
      v-model:open="confirmReleaseOpen"
      title="Bewertung freigeben"
      description="Nach der Freigabe sieht die teilnehmende Person Punkte und Feedback."
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="confirmReleaseOpen = false">Abbrechen</UButton>
          <UButton color="primary" variant="solid" :loading="busy" @click="confirmRelease">Freigeben</UButton>
        </div>
      </template>
    </UModal>

    <ExamGradeImportModal
      v-if="importOpen"
      v-model:open="importOpen"
      title="Punkte importieren"
      description="Vergleiche die Punktwertänderungen vor dem Import."
      :headers="textExamGradeHeaders(maxima.length)"
      :file-prefix="`text-exam-grades-${run}-part${1 + offset / 25}`"
      :template-rows="
        (includeScores) =>
          textExamGradeTemplateRows(run, paper.revision, maxima.length, importRoster, includeScores)
      "
      :busy="busy"
      :disabled="disabled"
      :parse-file="parseImport"
      :commit="commitImport"
      @clear="pendingImportRows = []"
    />
  </section>
</template>
