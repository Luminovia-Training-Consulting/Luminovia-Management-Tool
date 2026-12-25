<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  sameObjectiveQuestion,
  validateStaffQuizDraft,
  type QuizConfigPayload,
  type StaffQuiz,
  type StaffQuizQuestion,
} from '~/lib/question-bank'

export type { QuizConfigPayload, StaffQuiz, StaffQuizQuestion }

export interface AppendBankQuestionRequest {
  seq: number
  question: StaffQuizQuestion
}

const props = defineProps<{
  quiz: StaffQuiz | null
  busy: boolean
  disabled?: boolean
  appendQuestion?: AppendBankQuestionRequest | null
}>()

const emit = defineEmits<{
  save: [payload: QuizConfigPayload]
  'update:linkedIds': [ids: string[]]
  'update:questionCount': [count: number]
}>()

function blankQuestion(): StaffQuizQuestion {
  return { prompt: '', options: ['', ''], correct: 0 }
}

function cloneQuestion(q: StaffQuizQuestion): StaffQuizQuestion {
  return {
    prompt: q.prompt,
    options: [...q.options],
    correct: Math.min(Math.max(0, q.correct), Math.max(0, q.options.length - 1)),
    ...(q.source ? { source: { question_id: q.source.question_id, revision: q.source.revision } } : {}),
    ...(q.h5p_attribution !== undefined ? { h5p_attribution: q.h5p_attribution } : {}),
  }
}

function cloneQuestions(source: StaffQuizQuestion[] | undefined): StaffQuizQuestion[] {
  return source?.length ? source.map(cloneQuestion) : [blankQuestion()]
}

const published = ref(props.quiz?.published ?? false)
const passPercent = ref(String(props.quiz?.pass_percent ?? 70))
const maxAttempts = ref(String(props.quiz?.max_attempts ?? 3))
const questions = ref<StaffQuizQuestion[]>(cloneQuestions(props.quiz?.questions))
const sourceSnapshots = new Map<string, Pick<StaffQuizQuestion, 'prompt' | 'options' | 'correct'>>()

function snapshotSources(list: readonly StaffQuizQuestion[]) {
  sourceSnapshots.clear()
  for (const q of list) {
    if (q.source) {
      sourceSnapshots.set(q.source.question_id, {
        prompt: q.prompt,
        options: [...q.options],
        correct: q.correct,
      })
    }
  }
}
snapshotSources(questions.value)

let lastSyncedVersion = props.quiz?.version ?? -1
watch(
  () => props.quiz,
  (next) => {
    const nextVersion = next?.version ?? -1
    if (nextVersion === lastSyncedVersion && next !== null) return
    lastSyncedVersion = nextVersion
    published.value = next?.published ?? false
    passPercent.value = String(next?.pass_percent ?? 70)
    maxAttempts.value = String(next?.max_attempts ?? 3)
    const cloned = cloneQuestions(next?.questions)
    snapshotSources(cloned)
    questions.value = cloned
  },
)

watch(
  () => props.appendQuestion,
  (req) => {
    if (!req || questions.value.length >= 20) return
    const incomingId = req.question.source?.question_id
    if (incomingId && questions.value.some((q) => q.source?.question_id === incomingId)) return
    const nextQuestion = cloneQuestion(req.question)
    if (nextQuestion.source) {
      sourceSnapshots.set(nextQuestion.source.question_id, {
        prompt: nextQuestion.prompt,
        options: [...nextQuestion.options],
        correct: nextQuestion.correct,
      })
    }
    questions.value = [...questions.value, nextQuestion]
  },
)

const activeLinkedIds = computed(() =>
  questions.value.map((q) => q.source?.question_id).filter((id): id is string => Boolean(id)),
)
watch(activeLinkedIds, (ids) => emit('update:linkedIds', ids), { immediate: true })
watch(
  () => questions.value.length,
  (count) => emit('update:questionCount', count),
  { immediate: true },
)

function isSourceModified(q: StaffQuizQuestion): boolean {
  if (!q.source) return false
  const original = sourceSnapshots.get(q.source.question_id)
  if (!original) return false
  return !sameObjectiveQuestion(original, {
    prompt: q.prompt.trim(),
    options: q.options.map((opt) => opt.trim()),
    correct: q.correct,
  })
}

const validationError = computed(() =>
  validateStaffQuizDraft({
    passPercent: passPercent.value,
    maxAttempts: maxAttempts.value,
    questions: questions.value,
    poolDrawCount: props.quiz?.pool?.draw_count,
    isQuestionUnlinked: isSourceModified,
  }),
)

function addQuestion() {
  if (questions.value.length >= 20) return
  questions.value = [...questions.value, blankQuestion()]
}

function removeQuestion(index: number) {
  if (questions.value.length <= 1) return
  questions.value = questions.value.filter((_, i) => i !== index)
}

function addOption(questionIndex: number) {
  const q = questions.value[questionIndex]
  if (!q || q.options.length >= 6) return
  q.options.push('')
}

function removeOption(questionIndex: number, optionIndex: number) {
  const q = questions.value[questionIndex]
  if (!q || q.options.length <= 2) return
  q.options.splice(optionIndex, 1)
  if (q.correct === optionIndex) q.correct = -1
  else if (q.correct > optionIndex) q.correct -= 1
  if (q.correct >= q.options.length) q.correct = q.options.length - 1
}

function setCorrect(questionIndex: number, optionIndex: number) {
  const q = questions.value[questionIndex]
  if (!q) return
  q.correct = optionIndex
}

function submit() {
  if (validationError.value || props.busy || props.disabled) return
  emit('save', {
    published: published.value,
    pass_percent: Number(passPercent.value),
    max_attempts: Number(maxAttempts.value),
    ...(props.quiz?.pool !== undefined ? { pool: props.quiz.pool } : {}),
    questions: questions.value.map((q) => {
      const trimmed = {
        prompt: q.prompt.trim(),
        options: q.options.map((opt) => opt.trim()),
        correct: q.correct,
      }
      const keepSource = Boolean(q.source && !isSourceModified(q))
      return {
        ...trimmed,
        ...(keepSource && q.source
          ? {
              source: { question_id: q.source.question_id, revision: q.source.revision },
              ...(q.h5p_attribution !== undefined ? { h5p_attribution: q.h5p_attribution } : {}),
            }
          : {}),
      }
    }),
  })
}
</script>

<template>
  <form class="grid min-w-0 gap-4 text-sm" @submit.prevent="submit">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <UBadge color="neutral" variant="outline" class="tabular-nums">
          Version {{ quiz?.version ?? 0 }}
        </UBadge>
        <UBadge :color="published ? 'success' : 'neutral'" variant="subtle">
          {{ published ? 'Veröffentlicht' : 'Entwurf' }}
        </UBadge>
      </div>
      <span class="text-xs text-muted tabular-nums">{{ questions.length }} / 20 Fragen</span>
    </div>

    <fieldset :disabled="busy || disabled" class="grid min-w-0 gap-4">
      <div class="grid gap-3 sm:grid-cols-2">
        <UFormField label="Bestehensgrenze (%)" name="pass_percent" required>
          <UInput
            :model-value="passPercent"
            type="number"
            :min="50"
            :max="100"
            required
            class="w-full"
            @update:model-value="passPercent = String($event ?? '')"
          />
        </UFormField>
        <UFormField label="Maximale Versuche" name="max_attempts" required>
          <UInput
            :model-value="maxAttempts"
            type="number"
            :min="1"
            :max="10"
            required
            class="w-full"
            @update:model-value="maxAttempts = String($event ?? '')"
          />
        </UFormField>
      </div>

      <UCheckbox
        :model-value="published"
        label="Wissenscheck für Teilnehmende veröffentlichen"
        @update:model-value="published = $event === true"
      />

      <div
        v-for="(question, qi) in questions"
        :key="qi"
        class="grid min-w-0 gap-3 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3.5"
      >
        <div class="flex items-center justify-between gap-2">
          <strong class="font-medium">Frage {{ qi + 1 }}</strong>
          <UButton
            v-if="questions.length > 1"
            type="button"
            color="error"
            variant="ghost"
            size="sm"
            icon="i-lucide-trash-2"
            :aria-label="`Frage ${qi + 1} entfernen`"
            class="min-h-11 rounded-full lg:min-h-8"
            @click="removeQuestion(qi)"
          >
            Frage entfernen
          </UButton>
        </div>

        <UFormField :label="`Fragetext (Frage ${qi + 1})`" :name="`question-${qi}-prompt`" required>
          <UTextarea
            v-model="question.prompt"
            :rows="2"
            :maxlength="500"
            required
            class="w-full"
            placeholder="Frage eingeben …"
          />
        </UFormField>

        <div class="grid gap-2">
          <span class="text-xs font-medium text-muted">Antwortoptionen (richtige Antwort markieren)</span>
          <div v-for="(_, oi) in question.options" :key="oi" class="flex items-center gap-2">
            <UButton
              type="button"
              square
              size="sm"
              :color="question.correct === oi ? 'primary' : 'neutral'"
              :variant="question.correct === oi ? 'soft' : 'outline'"
              class="size-11 min-h-11 shrink-0 rounded-full lg:size-8 lg:min-h-8"
              :aria-label="`Frage ${qi + 1}, Option ${oi + 1} als richtig markieren`"
              :aria-pressed="question.correct === oi"
              @click="setCorrect(qi, oi)"
            >
              <UIcon
                v-if="question.correct === oi"
                name="i-lucide-circle-check"
                class="size-4 text-primary"
                aria-hidden="true"
              />
              <UIcon v-else name="i-lucide-circle" class="size-4 text-muted" aria-hidden="true" />
            </UButton>
            <UInput
              :model-value="question.options[oi] ?? ''"
              class="min-w-0 flex-1"
              :maxlength="300"
              required
              :aria-label="`Frage ${qi + 1}, Option ${oi + 1}`"
              :placeholder="`Option ${oi + 1}`"
              @update:model-value="question.options[oi] = String($event ?? '')"
            />
            <UButton
              v-if="question.options.length > 2"
              type="button"
              color="neutral"
              variant="ghost"
              square
              size="sm"
              icon="i-lucide-trash-2"
              class="size-11 min-h-11 shrink-0 rounded-full text-muted hover:text-error lg:size-8 lg:min-h-8"
              :aria-label="`Frage ${qi + 1}, Option ${oi + 1} entfernen`"
              @click="removeOption(qi, oi)"
            />
          </div>
          <UButton
            v-if="question.options.length < 6"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-plus"
            class="justify-self-start rounded-full"
            @click="addOption(qi)"
          >
            Option hinzufügen
          </UButton>
        </div>
      </div>

      <UButton
        v-if="questions.length < 20"
        type="button"
        color="neutral"
        variant="outline"
        icon="i-lucide-plus"
        class="justify-self-start rounded-full"
        @click="addQuestion"
      >
        Frage hinzufügen
      </UButton>
    </fieldset>

    <UAlert
      v-if="validationError"
      color="warning"
      variant="subtle"
      role="status"
      :description="validationError"
    />

    <div class="flex flex-wrap justify-end gap-2">
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy || disabled || !!validationError"
      >
        {{
          busy ? 'Wird gespeichert …' : published ? 'Quiz speichern & veröffentlichen' : 'Entwurf speichern'
        }}
      </UButton>
    </div>
  </form>
</template>
