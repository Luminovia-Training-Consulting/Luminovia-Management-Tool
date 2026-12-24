<script setup lang="ts">
import { CheckCircle2, Circle, Plus, Trash2 } from 'lucide-vue-next'
import { computed, ref, watch } from 'vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'

export interface StaffQuizQuestion {
  prompt: string
  options: string[]
  correct: number
}

export interface StaffQuiz {
  version: number
  published: boolean
  pass_percent: number
  max_attempts: number
  questions: StaffQuizQuestion[]
}

export interface QuizConfigPayload {
  questions: StaffQuizQuestion[]
  published: boolean
  pass_percent: number
  max_attempts: number
}

const props = defineProps<{
  quiz: StaffQuiz | null
  busy: boolean
  disabled?: boolean
}>()

const emit = defineEmits<{
  save: [payload: QuizConfigPayload]
}>()

function blankQuestion(): StaffQuizQuestion {
  return { prompt: '', options: ['', ''], correct: 0 }
}

function cloneQuestions(source: StaffQuizQuestion[] | undefined): StaffQuizQuestion[] {
  if (!source?.length) return [blankQuestion()]
  return source.map((q) => ({
    prompt: q.prompt,
    options: [...q.options],
    correct: Math.min(Math.max(0, q.correct), Math.max(0, q.options.length - 1)),
  }))
}

const published = ref(props.quiz?.published ?? false)
const passPercent = ref(String(props.quiz?.pass_percent ?? 70))
const maxAttempts = ref(String(props.quiz?.max_attempts ?? 3))
const questions = ref<StaffQuizQuestion[]>(cloneQuestions(props.quiz?.questions))

watch(
  () => props.quiz,
  (next) => {
    published.value = next?.published ?? false
    passPercent.value = String(next?.pass_percent ?? 70)
    maxAttempts.value = String(next?.max_attempts ?? 3)
    questions.value = cloneQuestions(next?.questions)
  },
)

const validationError = computed(() => {
  const threshold = Number(passPercent.value)
  const attempts = Number(maxAttempts.value)
  if (!Number.isInteger(threshold) || threshold < 50 || threshold > 100) {
    return 'Bestehensgrenze muss zwischen 50 % und 100 % liegen.'
  }
  if (!Number.isInteger(attempts) || attempts < 1 || attempts > 10) {
    return 'Maximale Versuche müssen zwischen 1 und 10 liegen.'
  }
  if (!questions.value.length || questions.value.length > 20) {
    return 'Bitte 1 bis 20 Fragen anlegen.'
  }
  for (let i = 0; i < questions.value.length; i++) {
    const q = questions.value[i]!
    const promptLen = q.prompt.trim().length
    if (promptLen < 1 || promptLen > 500) {
      return `Frage ${i + 1}: Bitte eine Frage mit 1–500 Zeichen eingeben.`
    }
    if (q.options.length < 2 || q.options.length > 6) {
      return `Frage ${i + 1}: Bitte 2 bis 6 Antwortoptionen angeben.`
    }
    if (q.correct < 0 || q.correct >= q.options.length) {
      return `Frage ${i + 1}: Bitte eine gültige richtige Antwort markieren.`
    }
    for (let j = 0; j < q.options.length; j++) {
      const optLen = q.options[j]!.trim().length
      if (optLen < 1 || optLen > 300) {
        return `Frage ${i + 1}, Option ${j + 1}: Bitte 1–300 Zeichen eingeben.`
      }
    }
  }
  return ''
})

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
  if (q.correct >= q.options.length) q.correct = q.options.length - 1
  else if (q.correct === optionIndex) q.correct = 0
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
    questions: questions.value.map((q) => ({
      prompt: q.prompt.trim(),
      options: q.options.map((opt) => opt.trim()),
      correct: q.correct,
    })),
  })
}
</script>

<template>
  <form class="grid min-w-0 gap-4 text-sm" @submit.prevent="submit">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <Badge variant="outline" class="tabular-nums"> Version {{ quiz?.version ?? 0 }} </Badge>
        <Badge :variant="published ? 'success' : 'secondary'">
          {{ published ? 'Veröffentlicht' : 'Entwurf' }}
        </Badge>
      </div>
      <span class="text-xs text-muted-foreground tabular-nums">{{ questions.length }} / 20 Fragen</span>
    </div>

    <fieldset :disabled="busy || disabled" class="grid min-w-0 gap-4">
      <div class="grid gap-3 sm:grid-cols-2">
        <label class="grid gap-1">
          <span class="font-medium">Bestehensgrenze (%)</span>
          <Input v-model="passPercent" type="number" min="50" max="100" required />
        </label>
        <label class="grid gap-1">
          <span class="font-medium">Maximale Versuche</span>
          <Input v-model="maxAttempts" type="number" min="1" max="10" required />
        </label>
      </div>

      <Checkbox v-model="published"> Wissenscheck für Teilnehmende veröffentlichen </Checkbox>

      <div
        v-for="(question, qi) in questions"
        :key="qi"
        class="grid min-w-0 gap-3 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3.5"
      >
        <div class="flex items-center justify-between gap-2">
          <strong class="font-medium">Frage {{ qi + 1 }}</strong>
          <Button
            v-if="questions.length > 1"
            type="button"
            variant="ghost"
            size="sm"
            shape="pill"
            class="text-danger hover:bg-danger/10"
            @click="removeQuestion(qi)"
          >
            <Trash2 class="size-3.5" aria-hidden="true" />
            Frage entfernen
          </Button>
        </div>

        <label class="grid gap-1">
          <span class="text-xs font-medium text-muted-foreground">Fragetext</span>
          <Textarea
            v-model="question.prompt"
            rows="2"
            maxlength="500"
            required
            placeholder="Frage eingeben …"
          />
        </label>

        <div class="grid gap-2">
          <span class="text-xs font-medium text-muted-foreground"
            >Antwortoptionen (richtige Antwort markieren)</span
          >
          <div v-for="(_, oi) in question.options" :key="oi" class="flex items-center gap-2">
            <Button
              type="button"
              size="icon"
              shape="pill"
              :variant="question.correct === oi ? 'tinted' : 'outline'"
              class="size-8 shrink-0"
              :aria-label="`Option ${oi + 1} als richtig markieren`"
              :aria-pressed="question.correct === oi"
              @click="setCorrect(qi, oi)"
            >
              <CheckCircle2 v-if="question.correct === oi" class="size-4 text-primary" aria-hidden="true" />
              <Circle v-else class="size-4 text-muted-foreground" aria-hidden="true" />
            </Button>
            <Input
              v-model="question.options[oi]"
              class="min-w-0 flex-1"
              maxlength="300"
              required
              :placeholder="`Option ${oi + 1}`"
            />
            <Button
              v-if="question.options.length > 2"
              type="button"
              variant="ghost"
              size="icon"
              shape="pill"
              class="size-8 shrink-0 text-muted-foreground hover:text-danger"
              :aria-label="`Option ${oi + 1} entfernen`"
              @click="removeOption(qi, oi)"
            >
              <Trash2 class="size-3.5" aria-hidden="true" />
            </Button>
          </div>
          <Button
            v-if="question.options.length < 6"
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            class="justify-self-start"
            @click="addOption(qi)"
          >
            <Plus class="size-3.5" aria-hidden="true" />
            Option hinzufügen
          </Button>
        </div>
      </div>

      <Button
        v-if="questions.length < 20"
        type="button"
        variant="outline"
        shape="pill"
        class="justify-self-start"
        @click="addQuestion"
      >
        <Plus class="size-4" aria-hidden="true" />
        Frage hinzufügen
      </Button>
    </fieldset>

    <Alert v-if="validationError" tone="warning">{{ validationError }}</Alert>

    <div class="flex flex-wrap justify-end gap-2">
      <Button type="submit" shape="pill" :disabled="busy || disabled || !!validationError">
        {{
          busy ? 'Wird gespeichert …' : published ? 'Quiz speichern & veröffentlichen' : 'Entwurf speichern'
        }}
      </Button>
    </div>
  </form>
</template>
