<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { initialDraft, type Answers, type Quiz, type QuizAction } from '~/lib/course-quiz'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ quiz: Quiz; disabled: boolean }>()
const emit = defineEmits<{ action: [action: QuizAction] }>()
const draft = shallowRef<Answers>(initialDraft(props.quiz))
const answers = ref<string[]>(draft.value.answers.map((n) => (n === null ? '' : String(n))))
const review = ref(false)
watch(
  () => props.quiz,
  (next) => {
    const fresh = initialDraft(next)
    draft.value = fresh
    answers.value = fresh.answers.map((n) => (n === null ? '' : String(n)))
    review.value = false
  },
)
const answeredCount = computed(() => answers.value.filter((value) => value !== '').length)
const dirty = computed(() => draft.value.answers.some((value, i) => answers.value[i] !== String(value ?? '')))
function selectOption(questionIndex: number, optionIndex: number) {
  if (props.disabled || review.value) return
  const next = [...answers.value]
  next[questionIndex] = String(optionIndex)
  answers.value = next
}
function safeSourceUrl(raw: string | null | undefined): string | null {
  if (!raw) return null
  try {
    const parsed = new URL(raw)
    return parsed.protocol === 'https:' || parsed.protocol === 'http:' ? parsed.href : null
  } catch {
    return null
  }
}
function formatChangeDate(value: string): string {
  const iso = /^\d{4}-\d{2}-\d{2}$/.test(value) ? value + 'T00:00:00Z' : value
  const time = Date.parse(iso)
  if (!Number.isFinite(time)) return value
  return getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeZone: 'UTC' }).format(new Date(time))
}
function respond(kind: 'save' | 'submit') {
  emit('action', {
    kind,
    data: { ...draft.value, answers: answers.value.map((n) => (n === '' ? null : Number(n))) },
  })
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'min-w-0 p-4' }">
    <fieldset class="grid min-w-0 gap-3 wrap-anywhere" :disabled="disabled">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display flex items-center gap-2 font-semibold">
          <UIcon name="i-lucide-brain-circuit" class="size-4 text-tone" aria-hidden="true" />
          Wissenscheck
        </h3>
        <div class="flex flex-wrap gap-2">
          <UBadge color="neutral" variant="outline" class="tabular-nums">
            {{ quiz.attempts }} / {{ quiz.max_attempts }} Versuche
          </UBadge>
          <UBadge v-if="quiz.questions.length" color="neutral" variant="subtle" class="tabular-nums">
            {{ answeredCount }} / {{ quiz.questions.length }} beantwortet
          </UBadge>
        </div>
      </div>
      <p class="text-xs text-muted-foreground">Bestehensgrenze {{ quiz.pass_percent }} %</p>
      <div v-if="quiz.last_score !== null" class="flex flex-wrap items-center gap-2">
        <span class="tabular-nums">Letztes Ergebnis {{ quiz.last_score }} %</span>
        <UBadge :color="quiz.passed ? 'success' : 'error'" variant="subtle">
          {{ quiz.passed ? 'Bestanden' : 'Nicht bestanden' }}
        </UBadge>
      </div>
      <template v-if="!quiz.passed && quiz.attempts < quiz.max_attempts">
        <UButton
          v-if="quiz.pool && !quiz.pool.request_id"
          color="primary"
          variant="solid"
          class="justify-self-start rounded-full"
          @click="emit('action', { kind: 'draw' })"
          >{{ quiz.pool.draw_count }} Fragen laden</UButton
        >
        <template v-else-if="quiz.questions.length">
          <div
            v-for="(question, i) in quiz.questions"
            :key="i"
            class="grid min-w-0 gap-2.5 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3.5"
          >
            <p class="font-medium">{{ i + 1 }}. {{ question.prompt }}</p>
            <div
              role="radiogroup"
              :aria-label="`Antworten zu Frage ${i + 1}`"
              class="grid gap-2 sm:grid-cols-2"
            >
              <UButton
                v-for="(answer, index) in question.options"
                :key="index"
                type="button"
                role="radio"
                :aria-checked="answers[i] === String(index)"
                :disabled="disabled || review"
                :color="answers[i] === String(index) ? 'primary' : 'neutral'"
                :variant="answers[i] === String(index) ? 'soft' : 'outline'"
                class="h-auto min-w-0 justify-start gap-2.5 rounded-xl px-3.5 py-2.5 text-left whitespace-normal wrap-anywhere"
                :class="answers[i] === String(index) && 'border-primary ring-1 ring-primary/40'"
                @click="selectOption(i, index)"
              >
                <UIcon
                  v-if="answers[i] === String(index)"
                  name="i-lucide-circle-check"
                  class="size-4 shrink-0 text-primary"
                  aria-hidden="true"
                />
                <UIcon
                  v-else
                  name="i-lucide-circle"
                  class="size-4 shrink-0 text-muted-foreground"
                  aria-hidden="true"
                />
                <span>{{ index + 1 }}. {{ answer }}</span>
              </UButton>
            </div>
            <PortalDisclosure v-if="question.h5p_attribution" label="Quellen und Lizenzen">
              <template
                v-for="(source, index) in [question.h5p_attribution, question.h5p_attribution.subcontent]"
                :key="index"
              >
                <div v-if="source" class="grid gap-1">
                  <p>{{ source.title }} · {{ source.authors.map((author) => author.name).join(', ') }}</p>
                  <div class="flex flex-wrap items-center gap-3">
                    <a
                      :href="
                        source.license === 'CC0-1.0'
                          ? 'https://creativecommons.org/publicdomain/zero/1.0/'
                          : 'https://creativecommons.org/licenses/by/4.0/'
                      "
                      rel="noopener noreferrer"
                      target="_blank"
                      class="underline"
                      >{{ source.license }}</a
                    >
                    <a
                      v-if="safeSourceUrl(source.source_url)"
                      :href="safeSourceUrl(source.source_url)!"
                      rel="noopener noreferrer"
                      target="_blank"
                      class="underline wrap-anywhere"
                      >{{ source.source_url }}</a
                    >
                    <span v-else-if="source.source_url" class="text-muted-foreground wrap-anywhere">{{
                      source.source_url
                    }}</span>
                  </div>
                  <p>{{ source.license_notice }}</p>
                  <p v-for="(change, n) in source.changes" :key="n" class="text-xs text-muted-foreground">
                    {{ formatChangeDate(change.date) }} · {{ change.author }} · {{ change.log }}
                  </p>
                </div>
              </template>
              <p class="mt-1 text-xs text-muted-foreground">Aus H5P ins Kursformat übertragen.</p>
            </PortalDisclosure>
          </div>
          <template v-if="review">
            <UAlert
              color="warning"
              variant="subtle"
              role="status"
              description="Diese Abgabe zählt als Versuch. Die Antworten lassen sich danach nicht mehr ändern."
            />
            <div class="flex flex-wrap gap-2">
              <UButton color="primary" variant="solid" class="rounded-full" @click="respond('submit')"
                >Verbindlich abgeben</UButton
              >
              <UButton color="neutral" variant="outline" class="rounded-full" @click="review = false"
                >Zurück</UButton
              >
            </div>
          </template>
          <UButton
            v-else-if="dirty"
            color="primary"
            variant="solid"
            class="justify-self-start rounded-full"
            @click="respond('save')"
            >Antworten zwischenspeichern</UButton
          >
          <UButton
            v-else
            color="primary"
            variant="solid"
            class="justify-self-start rounded-full"
            :disabled="answers.includes('') || !quiz.draft"
            @click="review = true"
            >Abgabe prüfen</UButton
          >
        </template>
      </template>
    </fieldset>
  </UCard>
</template>
