<script setup lang="ts">
import { BrainCircuit } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref } from 'vue'
import { initialDraft, type Quiz, type QuizAction } from '~/lib/course-quiz'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ quiz: Quiz; disabled: boolean }>()
const emit = defineEmits<{ action: [action: QuizAction] }>()
const draft = initialDraft(props.quiz)
const answers = ref(draft.answers.map((n) => (n === null ? '' : String(n))))
const answeredCount = computed(() => answers.value.filter((value) => value !== '').length)
const dirty = computed(() => draft.answers.some((value, i) => answers.value[i] !== String(value ?? '')))
const review = ref(false)
function respond(kind: 'save' | 'submit') {
  emit('action', {
    kind,
    data: { ...draft, answers: answers.value.map((n) => (n === '' ? null : Number(n))) },
  })
}
</script>
<template>
  <Card class="min-w-0 p-4">
    <fieldset class="grid min-w-0 gap-3 wrap-anywhere" :disabled="disabled">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="flex items-center gap-2 font-semibold">
          <BrainCircuit class="size-4 text-primary" aria-hidden="true" />
          Wissenscheck
        </h3>
        <div class="flex flex-wrap gap-2">
          <Badge variant="outline" class="tabular-nums">
            {{ quiz.attempts }} / {{ quiz.max_attempts }} Versuche
          </Badge>
          <Badge v-if="quiz.questions.length" variant="secondary" class="tabular-nums">
            {{ answeredCount }} / {{ quiz.questions.length }} beantwortet
          </Badge>
        </div>
      </div>
      <p class="text-muted-foreground">
        {{ quiz.attempts }} von {{ quiz.max_attempts }} Versuchen · Bestehensgrenze {{ quiz.pass_percent }} %
      </p>
      <div v-if="quiz.last_score !== null" class="flex flex-wrap items-center gap-2">
        <span class="tabular-nums">Letztes Ergebnis {{ quiz.last_score }} %</span>
        <Badge :variant="quiz.passed ? 'success' : 'destructive'">
          {{ quiz.passed ? 'Bestanden' : 'Nicht bestanden' }}
        </Badge>
      </div>
      <template v-if="!quiz.passed && quiz.attempts < quiz.max_attempts">
        <Button v-if="quiz.pool && !quiz.pool.request_id" @click="emit('action', { kind: 'draw' })"
          >{{ quiz.pool.draw_count }} Fragen laden</Button
        >
        <template v-else-if="quiz.questions.length">
          <div
            v-for="(question, i) in quiz.questions"
            :key="i"
            class="grid min-w-0 gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3"
          >
            <label class="grid gap-1.5"
              ><span class="font-medium">{{ i + 1 }}. {{ question.prompt }}</span>
              <Select v-model="answers[i]" :disabled="review"
                ><option value="">Antwort wählen</option>
                <option v-for="(answer, index) in question.options" :key="index" :value="String(index)">
                  {{ index + 1 }}. {{ answer }}
                </option></Select
              ></label
            >
            <ol class="list-decimal ps-5 text-muted-foreground">
              <li v-for="(answer, index) in question.options" :key="index">{{ answer }}</li>
            </ol>
            <Disclosure v-if="question.h5p_attribution" label="Quellen und Lizenzen">
              <template
                v-for="(source, index) in [question.h5p_attribution, question.h5p_attribution.subcontent]"
                :key="index"
              >
                <div v-if="source">
                  <p>{{ source.title }} · {{ source.authors.map((author) => author.name).join(', ') }}</p>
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
                  <p>{{ source.source_url }}</p>
                  <p>{{ source.license_notice }}</p>
                  <p v-for="(change, n) in source.changes" :key="n">
                    {{ change.date }} · {{ change.author }} · {{ change.log }}
                  </p>
                </div>
              </template>
              <p>Aus H5P ins Kursformat übertragen.</p>
            </Disclosure>
          </div>
          <template v-if="review">
            <Alert tone="warning">
              Diese Abgabe zählt als Versuch. Die Antworten lassen sich danach nicht mehr ändern.
            </Alert>
            <div class="flex flex-wrap gap-2">
              <Button @click="respond('submit')">Verbindlich abgeben</Button>
              <Button variant="outline" @click="review = false">Zurück</Button>
            </div>
          </template>
          <Button v-else-if="dirty" class="justify-self-start" @click="respond('save')"
            >Antworten zwischenspeichern</Button
          >
          <Button
            v-else
            class="justify-self-start"
            :disabled="answers.includes('') || !quiz.draft"
            @click="review = true"
            >Abgabe prüfen</Button
          >
        </template>
      </template>
    </fieldset>
  </Card>
</template>
