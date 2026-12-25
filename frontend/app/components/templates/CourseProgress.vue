<script setup lang="ts">
import { defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { downloadCourseDocument } from '~/lib/document-download'
import { issueCompletion, attemptQuiz, type QuizAction } from '~/lib/course-quiz'
import { courseRpc } from '~/lib/course-request'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

const decisionSchema = z.object({
  accepted: z.boolean(),
  revision: z.int().nonnegative(),
})
const completionPolicySchema = z.object({
  version: z.int().nonnegative(),
  attendance_percent: z.int().min(0).max(100),
  assignment: z
    .object({
      title: z.string(),
      met: z.boolean(),
      exception: decisionSchema,
    })
    .nullable(),
  competency: z
    .object({
      title: z.string(),
      minimum_level: z.string(),
      met: z.boolean(),
      exception: decisionSchema,
      review_available: z.boolean(),
    })
    .nullable(),
  verification: decisionSchema.nullable(),
  target_at: z.iso.datetime({ offset: true }).nullable(),
})
const completionWithPolicySchema = z.object({
  enrolment_completed: z.boolean(),
  session_count: z.int().nonnegative(),
  ended_count: z.int().nonnegative(),
  verified_count: z.int().nonnegative(),
  ends_at: z.iso.datetime({ offset: true }).nullable(),
  quiz_version: z.int().nullable(),
  quiz_passed: z.boolean(),
  reverify_required: z.boolean(),
  rule_version: z.int(),
  state: z.enum(['pending', 'ready', 'issued']),
  policy: completionPolicySchema.optional(),
})
type CompletionWithPolicy = z.infer<typeof completionWithPolicySchema>

const CourseQuiz = defineAsyncComponent(() => import('~/components/organisms/CourseQuiz.vue'))
const CourseCompletionPolicyPanel = defineAsyncComponent(
  () => import('~/components/templates/CourseCompletionPolicyPanel.vue'),
)
const props = defineProps<{ ctx: WorkspaceContext; room: CourseWorkspace; disabled: boolean }>()
const emit = defineEmits<{ reload: [] }>()
const status = shallowRef<CompletionWithPolicy>()
const busy = ref(false)
const warning = ref('')
const needsRefresh = ref(false)

watch(
  () => props.room,
  (next, prev) => {
    needsRefresh.value = false
    warning.value = ''
    if (next.id !== prev?.id) status.value = undefined
  },
)

function formatTargetAt(value: string): string {
  const parsed = new Date(value)
  if (Number.isNaN(parsed.getTime())) return value
  return getDateTimeFormatter('de-DE', {
    dateStyle: 'medium',
    timeStyle: 'short',
    timeZone: props.room.zone || undefined,
  }).format(parsed)
}

async function readCompletionWithPolicy(): Promise<CompletionWithPolicy> {
  if (props.ctx.run !== props.room.id || !props.room.lms || !props.room.access.learner) {
    throw new Error('denied')
  }
  return completionWithPolicySchema.parse(
    await courseRpc(props.ctx, 'course_completion_status', { p_run_id: props.room.id, p_user_id: null }),
  )
}

async function perform(operation: () => Promise<unknown>, write = false) {
  if (props.disabled || busy.value || props.ctx.signal.aborted) return
  warning.value = ''
  needsRefresh.value = false
  busy.value = true
  try {
    await operation()
    if (write && !props.ctx.signal.aborted) emit('reload')
  } catch {
    if (!props.ctx.signal.aborted) {
      warning.value = write
        ? 'Speicherung nicht bestätigt. Bitte Unterricht aktualisieren und den Stand prüfen.'
        : 'Abruf fehlgeschlagen. Bitte erneut versuchen.'
      needsRefresh.value = write
    }
  } finally {
    busy.value = false
  }
}
function check() {
  void perform(async () => {
    status.value = await readCompletionWithPolicy()
  })
}
function reloadProgress() {
  needsRefresh.value = false
  warning.value = ''
  emit('reload')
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
      :disabled="disabled || busy || !room.writable"
      @action="quiz"
    />
    <fieldset
      v-if="
        room.exams?.documents.length || room.exams?.required || (room.access.learner && !room.access.staff)
      "
      class="grid min-w-0 gap-4"
      :disabled="disabled || busy"
    >
      <UCard
        v-if="room.exams?.documents.length || room.exams?.required"
        :class="[portalCardClass({ accent: 'mint' }), 'min-w-0']"
        :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display flex items-center gap-2 font-semibold">
            <UIcon name="i-lucide-file-check-2" class="size-4 text-tone" aria-hidden="true" />
            Prüfung
          </h3>
          <UBadge v-if="room.exams.required" color="primary" variant="subtle">Pflichtprüfung</UBadge>
        </div>
        <p v-if="!room.exams.documents.length" class="text-muted">Keine Prüfungsunterlagen freigegeben.</p>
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
          <div class="flex flex-wrap items-center gap-1.5">
            <UBadge v-if="room.ended" color="neutral" variant="outline">Kurs beendet</UBadge>
            <UBadge v-else color="primary" variant="outline">Aktiv eingeschrieben</UBadge>
            <UBadge v-if="room.completion || status?.state === 'issued'" color="success" variant="subtle"
              >Ausgestellt</UBadge
            >
            <UBadge v-else-if="status?.state === 'ready'" color="success" variant="subtle">Bereit</UBadge>
            <UBadge v-else-if="status?.reverify_required" color="warning" variant="subtle"
              >Prüfung nötig</UBadge
            >
            <UBadge v-else-if="status" color="neutral" variant="soft">Offen</UBadge>
          </div>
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
              <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
                <span>Bestätigte Anwesenheit</span>
                <span class="tabular-nums">{{ status.verified_count }} von {{ status.session_count }}</span>
              </div>
              <UProgress
                :model-value="status.verified_count"
                :max="Math.max(status.session_count, 1)"
                size="sm"
                :ui="{ base: 'bg-surface-muted', indicator: 'bg-tone' }"
                aria-label="Fortschritt der Anwesenheit"
              />
              <p class="text-xs text-muted tabular-nums">
                Beendete Termine: {{ status.ended_count }} von {{ status.session_count }}
                <template v-if="status.policy">
                  · Mindestanwesenheit: {{ status.policy.attendance_percent }} %
                </template>
              </p>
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
            <div
              v-if="status.policy"
              class="grid gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 p-3 text-xs"
              aria-label="Abschlussrichtlinie"
            >
              <p class="font-medium text-default">
                Abschlussrichtlinie (Version {{ status.policy.version }})
              </p>
              <dl class="grid gap-2 sm:grid-cols-2">
                <div>
                  <dt class="text-muted">Mindestanwesenheit</dt>
                  <dd class="font-medium tabular-nums">{{ status.policy.attendance_percent }} %</dd>
                </div>
                <div v-if="status.policy.target_at">
                  <dt class="text-muted">Zieldatum</dt>
                  <dd class="font-medium tabular-nums">{{ formatTargetAt(status.policy.target_at) }}</dd>
                </div>
                <div v-if="status.policy.assignment" class="grid gap-1 sm:col-span-2">
                  <dt class="text-muted">Pflichtaufgabe</dt>
                  <dd class="flex flex-wrap items-center gap-2">
                    <span class="font-medium">{{ status.policy.assignment.title || 'Aufgabe' }}</span>
                    <UBadge
                      :color="
                        status.policy.assignment.met || status.policy.assignment.exception.accepted
                          ? 'success'
                          : 'neutral'
                      "
                      :variant="
                        status.policy.assignment.met || status.policy.assignment.exception.accepted
                          ? 'subtle'
                          : 'soft'
                      "
                    >
                      {{
                        status.policy.assignment.met
                          ? 'Erfüllt'
                          : status.policy.assignment.exception.accepted
                            ? 'Ausnahme akzeptiert'
                            : 'Offen'
                      }}
                    </UBadge>
                  </dd>
                </div>
                <div v-if="status.policy.competency" class="grid gap-1 sm:col-span-2">
                  <dt class="text-muted">Kompetenznachweis</dt>
                  <dd class="flex flex-wrap items-center gap-2">
                    <span class="font-medium">
                      {{ status.policy.competency.title || 'Kompetenz' }}
                      <template v-if="status.policy.competency.minimum_level">
                        · mind. {{ status.policy.competency.minimum_level }}
                      </template>
                    </span>
                    <UBadge
                      :color="
                        status.policy.competency.met || status.policy.competency.exception.accepted
                          ? 'success'
                          : 'neutral'
                      "
                      :variant="
                        status.policy.competency.met || status.policy.competency.exception.accepted
                          ? 'subtle'
                          : 'soft'
                      "
                    >
                      {{
                        status.policy.competency.met
                          ? 'Erfüllt'
                          : status.policy.competency.exception.accepted
                            ? 'Ausnahme akzeptiert'
                            : 'Offen'
                      }}
                    </UBadge>
                  </dd>
                  <span
                    v-if="!status.policy.competency.met && !status.policy.competency.review_available"
                    class="text-muted"
                  >
                    Bewertung derzeit nicht verfügbar.
                  </span>
                </div>
                <div v-if="status.policy.verification" class="grid gap-1 sm:col-span-2">
                  <dt class="text-muted">Dozentenbestätigung</dt>
                  <dd>
                    <UBadge
                      :color="status.policy.verification.accepted ? 'success' : 'neutral'"
                      :variant="status.policy.verification.accepted ? 'subtle' : 'soft'"
                    >
                      {{ status.policy.verification.accepted ? 'Bestätigt' : 'Offen' }}
                    </UBadge>
                  </dd>
                </div>
              </dl>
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
              @click="reloadProgress"
              >Bescheinigung laden</UButton
            >
          </template>
        </template>
      </UCard>
    </fieldset>
    <UAlert v-if="warning" color="error" variant="subtle" role="alert" :description="warning" />
    <UButton
      v-if="needsRefresh"
      color="neutral"
      variant="outline"
      icon="i-lucide-refresh-cw"
      class="justify-self-start rounded-full"
      :disabled="disabled || busy"
      @click="reloadProgress"
    >
      Unterricht aktualisieren
    </UButton>
    <CourseCompletionPolicyPanel
      v-if="room.lms && room.access.staff"
      :run="room.id"
      :academy="room.academy"
      :read-only="!room.writable"
      :disabled="disabled || busy"
      @changed="reloadProgress"
    />
  </div>
</template>
