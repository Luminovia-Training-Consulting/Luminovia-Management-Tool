<script setup lang="ts">
import { Award, FileCheck2 } from 'lucide-vue-next'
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
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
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
    <fieldset
      v-if="
        room.exams?.documents.length || room.exams?.required || (room.access.learner && !room.access.staff)
      "
      class="grid min-w-0 gap-4"
      :disabled="disabled || busy || locked"
    >
      <Card v-if="room.exams?.documents.length || room.exams?.required" class="grid min-w-0 gap-3 p-4">
        <h3 class="flex items-center gap-2 font-semibold">
          <FileCheck2 class="size-4 text-primary" aria-hidden="true" />
          Prüfung
        </h3>
        <p v-if="!room.exams.documents.length" class="text-muted-foreground">
          Keine Prüfungsunterlagen freigegeben.
        </p>
        <Button
          v-for="document in room.exams.documents"
          :key="document.id"
          variant="outline"
          class="min-w-0 justify-self-start wrap-anywhere"
          @click="download(document.id, 'exam')"
          >{{ document.name }} · Version {{ document.version }}</Button
        >
      </Card>
      <Card v-if="room.access.learner && !room.access.staff" class="grid min-w-0 gap-3 p-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="flex items-center gap-2 font-semibold">
            <Award class="size-4 text-primary" aria-hidden="true" />
            Abschluss &amp; Bescheinigung
          </h3>
          <Badge v-if="room.completion || status?.state === 'issued'" variant="success">Ausgestellt</Badge>
          <Badge v-else-if="status?.state === 'ready'" variant="success">Bereit</Badge>
          <Badge v-else-if="status?.reverify_required" variant="warning">Prüfung nötig</Badge>
          <Badge v-else-if="status" variant="secondary">Offen</Badge>
        </div>
        <Button
          v-if="room.completion"
          variant="outline"
          class="justify-self-start"
          @click="download(room.completion.id, 'completion')"
          >Bescheinigung herunterladen</Button
        >
        <template v-else>
          <Button variant="outline" class="justify-self-start" @click="check"
            >Abschlussvoraussetzungen prüfen</Button
          >
          <template v-if="status">
            <div class="grid gap-1.5">
              <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                <span>Bestätigte Anwesenheit</span>
                <span class="tabular-nums">{{ status.verified_count }} von {{ status.session_count }}</span>
              </div>
              <progress
                :value="status.verified_count"
                :max="Math.max(status.session_count, 1)"
                aria-label="Fortschritt der Anwesenheit"
                class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
              />
            </div>
            <p>
              {{ status.verified_count }} von {{ status.session_count }} Terminen bestätigt ·
              {{ status.enrolment_completed ? 'Teilnahme abgeschlossen' : 'Teilnahme noch offen' }}
            </p>
            <div v-if="status.quiz_version !== null" class="flex flex-wrap items-center gap-2">
              <Badge :variant="status.quiz_passed ? 'success' : 'secondary'">
                {{ status.quiz_passed ? 'Wissenscheck bestanden' : 'Wissenscheck noch offen' }}
              </Badge>
            </div>
            <Alert v-if="status.reverify_required" tone="warning">
              Erneute Prüfung der Anwesenheit erforderlich.
            </Alert>
            <Button
              v-if="room.writable && status.state === 'ready'"
              class="justify-self-start"
              @click="perform(() => issueCompletion(ctx, room), true)"
              >Bescheinigung ausstellen</Button
            >
            <Button
              v-if="status.state === 'issued'"
              variant="outline"
              class="justify-self-start"
              @click="emit('reload')"
              >Bescheinigung laden</Button
            >
          </template>
        </template>
      </Card>
    </fieldset>
    <Alert v-if="warning" tone="destructive">{{ warning }}</Alert>
  </div>
</template>
