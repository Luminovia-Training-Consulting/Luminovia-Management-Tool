<script setup lang="ts">
import { defineAsyncComponent, ref, shallowRef } from 'vue'
import { downloadCourseDocument } from '~/lib/document-download'
import {
  readCompletion,
  issueCompletion,
  attemptQuiz,
  type Completion,
  type QuizAction,
} from '~/lib/course-quiz'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { portalCardClass } from '~/lib/tones'
const CourseQuiz = defineAsyncComponent(() => import('~/components/organisms/CourseQuiz.vue'))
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
      :key="`${room.quiz.version}:${room.quiz.attempts}:${room.quiz.draft?.revision ?? 0}`"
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
      <UCard
        v-if="room.exams?.documents.length || room.exams?.required"
        :class="[portalCardClass({ accent: 'mint' }), 'min-w-0']"
        :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
      >
        <h3 class="font-display flex items-center gap-2 font-semibold">
          <UIcon name="i-lucide-file-check-2" class="size-4 text-tone" aria-hidden="true" />
          Prüfung
        </h3>
        <p v-if="!room.exams.documents.length" class="text-muted-foreground">
          Keine Prüfungsunterlagen freigegeben.
        </p>
        <UButton
          v-for="document in room.exams.documents"
          :key="document.id"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="min-w-0 justify-self-start rounded-full wrap-anywhere"
          @click="download(document.id, 'exam')"
          >{{ document.name }} · Version {{ document.version }}</UButton
        >
      </UCard>
      <UCard
        v-if="room.access.learner && !room.access.staff"
        :class="[portalCardClass({ accent: 'yellow' }), 'min-w-0']"
        :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display flex items-center gap-2 font-semibold">
            <UIcon name="i-lucide-award" class="size-4 text-tone" aria-hidden="true" />
            Abschluss &amp; Bescheinigung
          </h3>
          <UBadge v-if="room.completion || status?.state === 'issued'" color="success" variant="subtle"
            >Ausgestellt</UBadge
          >
          <UBadge v-else-if="status?.state === 'ready'" color="success" variant="subtle">Bereit</UBadge>
          <UBadge v-else-if="status?.reverify_required" color="warning" variant="subtle"
            >Prüfung nötig</UBadge
          >
          <UBadge v-else-if="status" color="neutral" variant="soft">Offen</UBadge>
        </div>
        <UButton
          v-if="room.completion"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="justify-self-start rounded-full"
          @click="download(room.completion.id, 'completion')"
          >Bescheinigung herunterladen</UButton
        >
        <template v-else>
          <UButton
            color="neutral"
            variant="outline"
            icon="i-lucide-circle-check"
            class="justify-self-start rounded-full"
            @click="check"
            >Abschlussvoraussetzungen prüfen</UButton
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
                class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
              />
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <UBadge
                :color="status.enrolment_completed ? 'success' : 'neutral'"
                :variant="status.enrolment_completed ? 'subtle' : 'soft'"
              >
                {{ status.enrolment_completed ? 'Teilnahme abgeschlossen' : 'Teilnahme noch offen' }}
              </UBadge>
              <UBadge
                v-if="status.quiz_version !== null"
                :color="status.quiz_passed ? 'success' : 'neutral'"
                :variant="status.quiz_passed ? 'subtle' : 'soft'"
              >
                {{ status.quiz_passed ? 'Wissenscheck bestanden' : 'Wissenscheck noch offen' }}
              </UBadge>
            </div>
            <UAlert
              v-if="status.reverify_required"
              color="warning"
              variant="subtle"
              description="Erneute Prüfung der Anwesenheit erforderlich."
            />
            <UButton
              v-if="room.writable && status.state === 'ready'"
              color="primary"
              variant="solid"
              icon="i-lucide-award"
              class="justify-self-start rounded-full"
              @click="perform(() => issueCompletion(ctx, room), true)"
              >Bescheinigung ausstellen</UButton
            >
            <UButton
              v-if="status.state === 'issued'"
              color="neutral"
              variant="outline"
              icon="i-lucide-refresh-cw"
              class="justify-self-start rounded-full"
              @click="emit('reload')"
              >Bescheinigung laden</UButton
            >
          </template>
        </template>
      </UCard>
    </fieldset>
    <UAlert v-if="warning" color="error" variant="subtle" role="alert" :description="warning" />
  </div>
</template>
