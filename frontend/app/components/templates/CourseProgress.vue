<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { downloadCourseDocument } from '~/lib/document-download'
import {
  readCompletion,
  issueCompletion,
  attemptQuiz,
  type Completion,
  type QuizAction,
} from '~/lib/course-quiz'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import CourseQuiz from '~/components/organisms/CourseQuiz.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ ctx: WorkspaceContext; room: CourseWorkspace; disabled: boolean }>()
const emit = defineEmits<{ reload: [] }>()
const status = shallowRef<Completion>()
const busy = ref(false)
const warning = ref('')
const locked = ref(false)
async function perform(operation: () => Promise<unknown>, write = false) {
  if (props.disabled || busy.value || locked.value || props.ctx.signal.aborted) return
  warning.value = ''
  busy.value = true
  try {
    await operation()
    if (write && !props.ctx.signal.aborted) emit('reload')
  } catch {
    if (!props.ctx.signal.aborted) {
      warning.value = write
        ? 'Speicherung nicht bestätigt. Bitte Unterricht aktualisieren und den Stand prüfen.'
        : 'Abruf fehlgeschlagen. Bitte erneut versuchen.'
      locked.value = write
    }
  } finally {
    busy.value = false
  }
}
function check() {
  void perform(async () => {
    status.value = await readCompletion(props.ctx, props.room)
  })
}
function quiz(action: QuizAction) {
  void perform(() => attemptQuiz(props.ctx, props.room, action), true)
}
function download(id: string, kind: 'exam' | 'completion') {
  const name =
    kind === 'completion' && props.room.completion?.id === id
      ? 'Teilnahmebescheinigung.pdf'
      : kind === 'exam'
        ? props.room.exams?.documents.find((item) => item.id === id)?.name
        : undefined
  if (name) void perform(() => downloadCourseDocument({ ...props.ctx, courseDocument: { id, kind }, name }))
}
</script>
<template>
  <div class="grid min-w-0 gap-4">
    <CourseQuiz
      v-if="room.quiz"
      :quiz="room.quiz"
      :disabled="disabled || busy || locked || !room.writable"
      @action="quiz"
    />
    <fieldset class="grid min-w-0 gap-3" :disabled="disabled || busy || locked">
      <section
        v-if="room.exams?.documents.length || room.exams?.required"
        class="grid min-w-0 gap-2 border-t pt-3"
      >
        <h3 class="font-semibold">Prüfung</h3>
        <p v-if="!room.exams.documents.length">Keine Prüfungsunterlagen freigegeben.</p>
        <Button
          v-for="document in room.exams.documents"
          :key="document.id"
          variant="outline"
          class="min-w-0 wrap-anywhere"
          @click="download(document.id, 'exam')"
          >{{ document.name }} · Version {{ document.version }}</Button
        >
      </section>
      <template v-if="room.access.learner && !room.access.staff">
        <Button v-if="room.completion" variant="outline" @click="download(room.completion.id, 'completion')"
          >Bescheinigung herunterladen</Button
        >
        <template v-else>
          <Button variant="outline" @click="check">Abschlussvoraussetzungen prüfen</Button>
          <template v-if="status">
            <p>
              {{ status.verified_count }} von {{ status.session_count }} Terminen bestätigt ·
              {{ status.enrolment_completed ? 'Teilnahme abgeschlossen' : 'Teilnahme noch offen' }}
            </p>
            <p v-if="status.quiz_version !== null">
              {{ status.quiz_passed ? 'Wissenscheck bestanden' : 'Wissenscheck noch offen' }}
            </p>
            <p v-if="status.reverify_required">Erneute Prüfung der Anwesenheit erforderlich.</p>
            <Button
              v-if="room.writable && status.state === 'ready'"
              @click="perform(() => issueCompletion(ctx, room), true)"
              >Bescheinigung ausstellen</Button
            >
            <Button v-if="status.state === 'issued'" variant="outline" @click="emit('reload')"
              >Bescheinigung laden</Button
            >
          </template>
        </template>
      </template>
    </fieldset>
    <p v-if="warning" class="text-danger" role="alert">{{ warning }}</p>
  </div>
</template>
