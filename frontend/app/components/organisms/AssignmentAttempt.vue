<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { reviewFields, type Attempt, type Change } from '~/lib/course-assignments'
import { courseTime } from '~/lib/course-library'

type ReviewDraft = ReturnType<typeof reviewFields>

function cloneDraft(draft: ReviewDraft): ReviewDraft {
  return {
    feedback: draft.feedback,
    private_note: draft.private_note,
    scores: [...draft.scores],
    state: draft.state,
  }
}

function sameReviewDraft(a: ReviewDraft, b: ReviewDraft): boolean {
  return (
    a.feedback === b.feedback &&
    a.private_note === b.private_note &&
    a.state === b.state &&
    a.scores.length === b.scores.length &&
    a.scores.every((score, index) => score === b.scores[index])
  )
}

const props = withDefaults(
  defineProps<{
    row: Attempt
    zone: string
    review: boolean
    disabled: boolean
    canDownload?: boolean
  }>(),
  { canDownload: true },
)
const emit = defineEmits<{ change: [item: Change]; download: [] }>()
const form = ref(reviewFields(props.row))
const baseline = ref<ReviewDraft>(cloneDraft(form.value))
const remoteUpdated = ref(false)
let lastAttemptId = props.row.id
let lastReviewVersion = props.row.review?.version ?? 0
let submittedDraft: ReviewDraft | null = null

const isDirty = computed(() => !sameReviewDraft(form.value, baseline.value))

const states = {
  draft: 'Entwurf',
  revision_requested: 'Überarbeitung erbeten',
  released: 'Freigegeben',
}
const stateItems = (Object.entries(states) as Array<[keyof typeof states, string]>).map(([value, label]) => ({
  label,
  value,
}))

function applyServerRow(next: Attempt) {
  const nextFields = reviewFields(next)
  form.value = nextFields
  baseline.value = cloneDraft(nextFields)
  lastAttemptId = next.id
  lastReviewVersion = next.review?.version ?? 0
  remoteUpdated.value = false
  submittedDraft = null
}

function discardAndReloadReview() {
  applyServerRow(props.row)
}

function submitReview() {
  const snapshot = cloneDraft(form.value)
  submittedDraft = snapshot
  emit('change', { action: 'review', attempt: props.row.id, fields: snapshot })
}

watch(
  form,
  (next) => {
    if (submittedDraft && !sameReviewDraft(next, submittedDraft)) {
      submittedDraft = null
    }
  },
  { deep: true },
)

watch(
  () => props.row,
  (next) => {
    const nextFields = reviewFields(next)
    const nextVersion = next.review?.version ?? 0
    if (next.id !== lastAttemptId) {
      applyServerRow(next)
      return
    }
    if (submittedDraft && sameReviewDraft(submittedDraft, nextFields)) {
      applyServerRow(next)
      return
    }
    if (!isDirty.value) {
      applyServerRow(next)
      return
    }
    if (nextVersion !== lastReviewVersion) {
      baseline.value = cloneDraft(nextFields)
      lastReviewVersion = nextVersion
      remoteUpdated.value = true
    }
  },
)
</script>
<template>
  <article class="grid min-w-0 gap-2 rounded-lg border p-3">
    <h4 class="font-semibold wrap-anywhere">
      {{ row.team_title || row.display_name }} · Versuch {{ row.attempt_no }}
    </h4>
    <p class="wrap-anywhere text-xs text-muted">
      {{ courseTime(row.submitted_at, zone) }} · {{ row.file_name }}
    </p>
    <UButton
      v-if="row.file_version_id && canDownload"
      color="neutral"
      variant="outline"
      class="justify-self-start"
      :disabled="disabled"
      @click="emit('download')"
      >Abgabe herunterladen</UButton
    >
    <template v-if="row.review">
      <p>
        {{ states[row.review.state] }} · {{ row.review.scores.reduce((a, b) => a + b, 0) }} /
        {{ row.rubric.reduce((sum, c) => sum + (c.levels.at(-1)?.points ?? 0), 0) }} Punkte
      </p>
      <ul v-if="row.rubric.length" class="grid gap-1 rounded-lg bg-surface-muted/50 px-3 py-2 text-xs">
        <li
          v-for="(criterion, index) in row.rubric"
          :key="criterion.label"
          class="flex items-center justify-between gap-2"
        >
          <span class="min-w-0 truncate text-muted">{{ criterion.label }}</span>
          <span class="shrink-0 font-medium tabular-nums">
            {{ row.review.scores[index] ?? 0 }} / {{ criterion.levels.at(-1)?.points ?? 0 }}
          </span>
        </li>
      </ul>
      <p v-if="row.review.feedback" class="whitespace-pre-wrap wrap-anywhere">{{ row.review.feedback }}</p>
      <p
        v-if="review && row.review.private_note"
        class="whitespace-pre-wrap wrap-anywhere text-xs text-muted"
      >
        Interne Notiz: {{ row.review.private_note }}
      </p>
    </template>
    <p v-else class="text-muted">Noch nicht bewertet</p>
    <PortalDisclosure v-if="review" trigger-class="font-medium" label="Abgabe bewerten">
      <form class="mt-2 grid min-w-0 gap-2" @submit.prevent="submitReview">
        <UAlert
          v-if="remoteUpdated"
          color="warning"
          variant="subtle"
          role="status"
          description="Die Bewertung wurde im Hintergrund aktualisiert. Deine ungespeicherten Änderungen bleiben erhalten."
        />
        <UButton
          v-if="remoteUpdated"
          type="button"
          size="xs"
          color="neutral"
          variant="outline"
          class="justify-self-start"
          :disabled="disabled"
          @click="discardAndReloadReview"
        >
          Aktuellen Stand übernehmen
        </UButton>
        <fieldset :disabled="disabled" class="grid min-w-0 gap-2">
          <label v-for="(criterion, index) in row.rubric" :key="criterion.label" class="grid gap-1">
            {{ criterion.label }}
            <USelect
              v-model="form.scores[index]"
              :items="
                criterion.levels.map((level) => ({
                  label: `${level.label} · ${level.points}`,
                  value: String(level.points),
                }))
              "
              value-key="value"
              label-key="label"
            />
          </label>
          <label class="grid gap-1"
            >Feedback<UTextarea
              v-model="form.feedback"
              :required="form.state === 'revision_requested'"
              maxlength="4000"
          /></label>
          <label class="grid gap-1"
            >Interne Notiz<UTextarea v-model="form.private_note" maxlength="4000"
          /></label>
          <label class="grid gap-1"
            >Status
            <USelect
              :model-value="form.state"
              :items="stateItems"
              value-key="value"
              label-key="label"
              @update:model-value="
                form.state = $event === 'released' || $event === 'revision_requested' ? $event : 'draft'
              "
            />
          </label>
          <UButton type="submit" color="primary" variant="solid" class="justify-self-start">
            {{
              form.state === 'released'
                ? 'Bewertung freigeben'
                : form.state === 'revision_requested'
                  ? 'Überarbeitung anfordern'
                  : 'Bewertungsentwurf speichern'
            }}
          </UButton>
        </fieldset>
      </form>
    </PortalDisclosure>
  </article>
</template>
