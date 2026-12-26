<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import {
  formatRemainingTime,
  type ExamGradeImportRow,
  type ExamResults,
  type TimedExam,
} from '~/lib/course-exams'
import { acceptedFiles } from '~/lib/document-upload'
import { portalCardClass } from '~/lib/tones'
import { dateTime } from '../../../shared/courses/dates'
import { safeRandomUuid } from '~/lib/random-uuid'

const CourseTimedExamSchedule = defineAsyncComponent(
  () => import('~/components/organisms/CourseTimedExamSchedule.vue'),
)
const CourseTimedExamGrading = defineAsyncComponent(
  () => import('~/components/organisms/CourseTimedExamGrading.vue'),
)

const props = defineProps<{
  run: string
  zone: string
  exam: TimedExam | null
  publishedResults: ExamResults | null
  resultsLoading: boolean
  canEdit: boolean
  isLearner: boolean
  busy: boolean
  disabled: boolean
  conflict: boolean
  stagedVersion?: string
  submittedReceipt?: string
}>()

const emit = defineEmits<{
  saveSchedule: [
    payload: {
      title: string
      visible_from: string
      starts_at: string
      ends_at: string
      pass_percent: number
      version: number
    },
  ]
  saveExtraTime: [payload: { participantId: string; extraMinutes: number; expectedRevision: number }]
  stageSubmission: [payload: { file: File; clientId: string }]
  confirmSubmission: [versionId: string]
  saveGrades: [payload: { scores: Record<string, number>; version: number; publish: boolean }]
  importGrades: [payload: { version: number; rows: ExamGradeImportRow[] }]
  downloadSubmission: [payload: { versionId: string; fileName: string }]
  inspectLearner: [participantId: string]
  reload: []
}>()

const selectedFile = ref<{ file: File; clientId: string } | null>(null)
const confirmOpen = ref(false)
const nowMs = ref(Date.now())
const timer = setInterval(() => {
  nowMs.value = Date.now()
}, 1000)
onScopeDispose(() => clearInterval(timer))

const deadline = computed(() => props.exam?.learner_ends_at ?? props.exam?.ends_at ?? '')
const submittedAt = computed(() => props.submittedReceipt ?? props.exam?.submitted_at ?? null)
const readyVersion = computed(() => props.stagedVersion ?? props.exam?.draft?.version_id)
const closed = computed(() => {
  if (!props.exam) return true
  return props.exam.published || nowMs.value >= Date.parse(deadline.value)
})
const canSubmitWindow = computed(() =>
  Boolean(props.exam && !props.disabled && props.exam.open && props.exam.can_submit && !closed.value),
)
const remaining = computed(() => formatRemainingTime(deadline.value, nowMs.value))
const waitingReason = computed(() => {
  if (!props.exam) return ''
  if (closed.value) return 'Das Zeitfenster ist beendet.'
  if (!props.exam.open && nowMs.value < Date.parse(props.exam.starts_at)) {
    return 'Die Bearbeitung hat noch nicht begonnen.'
  }
  if (props.exam.open && props.exam.student_paper_available === false) {
    return 'Das Zeitfenster läuft. Die Kursleitung muss das Aufgabenblatt noch freigeben.'
  }
  return 'Die Abgabe ist derzeit nicht verfügbar.'
})

function onFileSelected(file: File) {
  selectedFile.value = { file, clientId: safeRandomUuid() }
}

function submitFile() {
  if (!selectedFile.value || props.busy || props.disabled) return
  emit('stageSubmission', selectedFile.value)
  selectedFile.value = null
}

function confirmFinalSubmit() {
  if (!readyVersion.value || !canSubmitWindow.value || submittedAt.value) return
  confirmOpen.value = false
  emit('confirmSubmission', readyVersion.value)
}
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <CourseTimedExamSchedule
      v-if="canEdit"
      :exam="exam"
      :zone="zone"
      :busy="busy"
      :disabled="disabled"
      :conflict="conflict"
      @save-schedule="emit('saveSchedule', $event)"
      @save-extra-time="emit('saveExtraTime', $event)"
      @reload="emit('reload')"
    />

    <UCard
      v-if="exam && isLearner && !canEdit"
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'grid min-w-0 gap-3 p-4 text-sm' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-base font-semibold">{{ exam.title }}</h3>
        <UBadge
          v-if="canSubmitWindow && !submittedAt"
          :color="remaining.minutes <= 10 ? 'warning' : 'info'"
          variant="subtle"
        >
          {{ remaining.label }}
        </UBadge>
      </div>
      <p class="text-xs text-muted">
        {{ dateTime(exam.starts_at, 'de-DE', zone) }} – {{ dateTime(deadline, 'de-DE', zone) }} ({{ zone }})
      </p>
      <UAlert
        v-if="submittedAt"
        color="success"
        variant="subtle"
        role="status"
        :description="`Abgegeben am ${dateTime(submittedAt, 'de-DE', zone)}`"
      />
      <p v-else-if="!canSubmitWindow" role="status" class="text-muted">{{ waitingReason }}</p>
      <template v-else>
        <form class="grid gap-3" @submit.prevent="submitFile">
          <PortalFilePicker
            label="Ausgefüllte Klausur (max. 10 MiB)"
            :accept="acceptedFiles"
            :disabled="busy || disabled"
            @select="onFileSelected"
          />
          <p v-if="selectedFile" class="text-xs text-muted wrap-anywhere">
            Ausgewählt: {{ selectedFile.file.name }}
          </p>
          <div class="flex flex-wrap gap-2">
            <UButton
              type="submit"
              color="neutral"
              variant="outline"
              icon="i-lucide-upload"
              class="rounded-full"
              :loading="busy"
              :disabled="!selectedFile || busy || disabled"
            >
              Datei hochladen
            </UButton>
            <UButton
              v-if="readyVersion && !selectedFile"
              type="button"
              color="primary"
              variant="solid"
              icon="i-lucide-send"
              class="rounded-full"
              :disabled="busy || disabled"
              @click="confirmOpen = true"
            >
              Verbindlich abgeben
            </UButton>
          </div>
        </form>
        <p v-if="readyVersion" class="text-xs text-muted">
          Dateiformat geprüft. Bestätige jetzt die verbindliche Abgabe.
        </p>
      </template>
    </UCard>

    <CourseTimedExamGrading
      v-if="exam && (exam.can_grade || exam.rows.length > 0)"
      :run="run"
      :exam="exam"
      :busy="busy"
      :disabled="disabled"
      :conflict="conflict"
      :learner-results="publishedResults"
      :learner-results-loading="resultsLoading"
      @save-grades="emit('saveGrades', $event)"
      @import-grades="emit('importGrades', $event)"
      @download-submission="emit('downloadSubmission', $event)"
      @inspect-learner="emit('inspectLearner', $event)"
      @reload="emit('reload')"
    />

    <p v-if="!exam && !canEdit" class="text-sm text-muted">
      Für diesen Kurs ist derzeit keine terminierte Klausur geplant.
    </p>

    <UModal
      v-model:open="confirmOpen"
      title="Verbindlich abgeben"
      description="Dateiformat geprüft. Nach der Abgabe kann die Datei nicht mehr ersetzt werden."
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="confirmOpen = false">Abbrechen</UButton>
          <UButton color="primary" variant="solid" :loading="busy" @click="confirmFinalSubmit">
            Verbindlich abgeben
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
