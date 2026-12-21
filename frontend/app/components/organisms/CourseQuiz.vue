<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref } from 'vue'
import { initialDraft, type Quiz, type QuizAction } from '~/lib/course-quiz'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ quiz: Quiz; disabled: boolean }>()
const emit = defineEmits<{ action: [action: QuizAction] }>()
const draft = initialDraft(props.quiz)
const answers = ref(draft.answers.map((n) => (n === null ? '' : String(n))))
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
  <fieldset class="grid min-w-0 gap-3 border-t pt-4 wrap-anywhere" :disabled="disabled">
    <h3 class="font-semibold">Wissenscheck</h3>
    <p>
      {{ quiz.attempts }} von {{ quiz.max_attempts }} Versuchen · Bestehensgrenze {{ quiz.pass_percent }} %
    </p>
    <p v-if="quiz.last_score !== null">
      Letztes Ergebnis {{ quiz.last_score }} % · {{ quiz.passed ? 'Bestanden' : 'Nicht bestanden' }}
    </p>
    <template v-if="!quiz.passed && quiz.attempts < quiz.max_attempts">
      <Button v-if="quiz.pool && !quiz.pool.request_id" @click="emit('action', { kind: 'draw' })"
        >{{ quiz.pool.draw_count }} Fragen laden</Button
      >
      <template v-else-if="quiz.questions.length">
        <div v-for="(question, i) in quiz.questions" :key="i" class="grid min-w-0 gap-2">
          <label
            >{{ i + 1 }}. {{ question.prompt }}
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
        <template v-if="review"
          ><p>Diese Abgabe zählt als Versuch. Die Antworten lassen sich danach nicht mehr ändern.</p>
          <Button @click="respond('submit')">Verbindlich abgeben</Button
          ><Button variant="outline" @click="review = false">Zurück</Button></template
        >
        <Button v-else-if="dirty" @click="respond('save')">Antworten zwischenspeichern</Button>
        <Button v-else :disabled="answers.includes('') || !quiz.draft" @click="review = true"
          >Abgabe prüfen</Button
        >
      </template>
    </template>
  </fieldset>
</template>
