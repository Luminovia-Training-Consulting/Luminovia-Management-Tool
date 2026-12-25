<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useCourseExams } from '~/composables/courses/useCourseExams'
import { filterExamDocuments, type ExamAudience } from '~/lib/course-exams'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { portalCardClass } from '~/lib/tones'
import { safeRandomUuid } from '~/lib/random-uuid'

const CourseTimedExam = defineAsyncComponent(() => import('~/components/templates/CourseTimedExam.vue'))
const CourseTextExam = defineAsyncComponent(() => import('~/components/templates/CourseTextExam.vue'))

const props = defineProps<{
  ctx: WorkspaceContext
  room: CourseWorkspace
  zone: string
  disabled?: boolean
}>()

const emit = defineEmits<{ reload: [] }>()

const {
  timedExam,
  pdfOptions,
  publishedResults,
  loading,
  pdfOptionsLoading,
  resultsLoading,
  busy,
  error,
  notice,
  conflict,
  stagedSubmissionVersion,
  submittedReceipt,
  canEdit,
  canPublishStudentPaper,
  hasStudentPaper,
  loadResults,
  updateRequired,
  uploadAndSharePdf,
  publishRetainedPdf,
  withdrawPdf,
  downloadExamPdf,
  downloadSubmission,
  saveSchedule,
  updateExtraTime,
  stageSubmission,
  confirmSubmission,
  saveGrades,
  importGrades,
  refresh,
} = useCourseExams({
  ctx: computed(() => props.ctx),
  room: computed(() => props.room),
  disabled: computed(() => Boolean(props.disabled)),
})

const activeTab = ref<string>('timed')
const requiredDraft = ref(Boolean(props.room.exams?.required))
const audience = ref<ExamAudience>('students')
const retainedVersion = ref('')
const examFile = ref<{ file: File; clientId: string } | null>(null)
const scannedVersionId = ref<string>()

watch(
  () => props.room.exams?.required,
  (val) => {
    requiredDraft.value = Boolean(val)
  },
)

const effectiveDisabled = computed(() => Boolean(props.disabled) || !props.room.writable)
const canUploadExam = computed(() => (props.room.academy ? canPublishStudentPaper.value : canEdit.value))
const audienceItems = computed(() => [
  { label: 'Aufgaben für Teilnehmende', value: 'students' },
  ...(props.room.access.staff ? [{ label: 'Lösungsschlüssel für das Kursteam', value: 'exam_staff' }] : []),
])
const retainedItems = computed(() =>
  pdfOptions.value.map((opt) => ({ label: `${opt.name} · Version ${opt.version}`, value: opt.id })),
)
const documents = computed(() =>
  filterExamDocuments(props.room.exams?.documents ?? [], {
    academy: props.room.academy,
    required: Boolean(props.room.exams?.required),
    isStaff: props.room.access.staff,
    isLearner: props.room.access.learner,
    canEdit: canEdit.value,
    examPaperOpen: timedExam.value?.open,
  }),
)
const tabs = computed<TabsItem[]>(() => [
  { value: 'timed', label: 'Klausur (PDF & Zeitplan)', slot: 'timed' },
  { value: 'text', label: 'Freitextprüfung', slot: 'text' },
  { value: 'results', label: 'Ergebnisse', slot: 'results' },
])
const paperBlocked = computed(() => audience.value === 'students' && !hasStudentPaper.value)

function onExamFileSelected(file: File) {
  scannedVersionId.value = undefined
  examFile.value = { file, clientId: safeRandomUuid() }
}

async function uploadSelectedExam() {
  if (!examFile.value || paperBlocked.value) return
  const nextScanned = await uploadAndSharePdf(
    examFile.value.file,
    examFile.value.clientId,
    audience.value,
    scannedVersionId.value,
    () => {
      examFile.value = null
      scannedVersionId.value = undefined
      emit('reload')
    },
  )
  scannedVersionId.value = nextScanned
}

function saveRequiredFlag() {
  void updateRequired(requiredDraft.value, () => emit('reload'))
}

function publishSelectedRetained() {
  if (!retainedVersion.value) return
  void publishRetainedPdf(retainedVersion.value, () => {
    retainedVersion.value = ''
    emit('reload')
  })
}

function removeDocument(id: string) {
  void withdrawPdf(id, () => emit('reload'))
}
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4 p-4 text-sm' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display flex items-center gap-2 text-base font-semibold">
          <UIcon name="i-lucide-file-check-2" class="size-4 text-tone" aria-hidden="true" />
          Prüfungen &amp; Unterlagen
        </h3>
        <UBadge :color="room.exams?.required ? 'primary' : 'neutral'" variant="subtle">
          {{ room.exams?.required ? 'Prüfung erforderlich' : 'Keine Pflichtprüfung' }}
        </UBadge>
      </div>

      <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
      <UAlert v-if="error" color="error" variant="soft" role="alert" :description="error" />

      <div
        v-if="canEdit"
        class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-hairline bg-surface-muted/35 p-3"
      >
        <USwitch
          v-model="requiredDraft"
          label="Prüfung für diesen Kurs erforderlich"
          :disabled="effectiveDisabled || busy || room.exams?.version === null"
        />
        <UButton
          color="primary"
          variant="soft"
          size="sm"
          class="rounded-full"
          :loading="busy"
          :disabled="effectiveDisabled || busy || requiredDraft === Boolean(room.exams?.required)"
          @click="saveRequiredFlag"
        >
          Einstellung speichern
        </UButton>
      </div>

      <PortalDisclosure
        v-if="canUploadExam || canPublishStudentPaper"
        label="Prüfungs-PDF hochladen & freigeben"
        content-class="grid gap-4 pt-3"
      >
        <p v-if="canEdit && !hasStudentPaper" class="text-xs text-muted">
          Speichere zuerst das Zeitfenster unter „Klausur (PDF &amp; Zeitplan)“, um ein Aufgabenblatt
          freizugeben.
        </p>
        <form v-if="canUploadExam" class="grid gap-3" @submit.prevent="uploadSelectedExam">
          <UFormField v-if="!room.academy || room.access.staff" label="Dokumenttyp">
            <USelect
              :model-value="audience"
              :items="audienceItems"
              value-key="value"
              label-key="label"
              class="w-full sm:max-w-sm"
              :disabled="busy || effectiveDisabled"
              @update:model-value="
                (val) => {
                  audience = val === 'exam_staff' ? 'exam_staff' : 'students'
                  examFile = null
                  scannedVersionId = undefined
                }
              "
            />
          </UFormField>
          <PortalFilePicker
            :label="
              audience === 'exam_staff'
                ? 'Lösungsschlüssel (PDF, max. 10 MiB)'
                : 'Prüfungsdatei (PDF, max. 10 MiB)'
            "
            accept=".pdf,application/pdf"
            :disabled="busy || effectiveDisabled"
            @select="onExamFileSelected"
          />
          <p v-if="examFile" class="text-xs text-muted wrap-anywhere">{{ examFile.file.name }}</p>
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            icon="i-lucide-upload"
            class="justify-self-start rounded-full"
            :loading="busy"
            :disabled="!examFile || busy || effectiveDisabled || paperBlocked"
          >
            {{
              scannedVersionId
                ? 'Freigabe erneut versuchen'
                : room.academy
                  ? 'Prüfen & freigeben'
                  : 'Hochladen & freigeben'
            }}
          </UButton>
        </form>

        <template v-if="canPublishStudentPaper">
          <USeparator />
          <p v-if="pdfOptionsLoading" class="text-xs text-muted">Vorhandene PDF-Fassungen werden geladen …</p>
          <p v-else-if="!pdfOptions.length" class="text-xs text-muted">
            Keine eigene formatgeprüfte PDF-Fassung zur Freigabe verfügbar.
          </p>
          <form v-else class="flex flex-wrap items-end gap-2" @submit.prevent="publishSelectedRetained">
            <UFormField label="Bereits formatgeprüfte Prüfungsdatei" class="min-w-60 flex-1">
              <USelect
                :model-value="retainedVersion || undefined"
                :items="retainedItems"
                value-key="value"
                label-key="label"
                placeholder="PDF-Fassung auswählen"
                class="w-full"
                :disabled="busy || effectiveDisabled"
                @update:model-value="(val) => (retainedVersion = typeof val === 'string' ? val : '')"
              />
            </UFormField>
            <UButton
              type="submit"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="!retainedVersion || busy"
            >
              Freigeben
            </UButton>
          </form>
        </template>
      </PortalDisclosure>

      <ul v-if="documents.length" class="grid gap-2">
        <li
          v-for="doc in documents"
          :key="doc.id"
          class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline bg-surface-muted/35 p-3"
        >
          <div class="min-w-0">
            <p class="font-medium wrap-anywhere">{{ doc.name }}</p>
            <p class="text-xs text-muted">
              Fassung {{ doc.version }} ·
              {{ doc.audience === 'exam_staff' ? 'Lösungsschlüssel' : 'Aufgabenblatt' }}
            </p>
          </div>
          <div class="flex flex-wrap gap-2">
            <UButton
              color="neutral"
              variant="outline"
              size="xs"
              icon="i-lucide-download"
              class="rounded-full"
              :disabled="busy"
              @click="downloadExamPdf(doc.id, doc.name)"
            >
              PDF laden
            </UButton>
            <UButton
              v-if="canEdit && (!room.academy || doc.can_remove === true)"
              color="error"
              variant="ghost"
              size="xs"
              icon="i-lucide-trash-2"
              class="rounded-full"
              :disabled="busy || effectiveDisabled"
              @click="removeDocument(doc.id)"
            >
              Zurücknehmen
            </UButton>
          </div>
        </li>
      </ul>
      <p v-else class="text-xs text-muted">Noch keine Prüfungsdatei freigegeben.</p>
    </UCard>

    <UTabs v-model="activeTab" :items="tabs" aria-label="Prüfungsbereiche" activation-mode="manual">
      <template #timed>
        <AsyncState v-if="loading && !timedExam" state="loading" variant="detail" :count="2" />
        <CourseTimedExam
          v-else
          :run="room.id"
          :zone="zone"
          :exam="timedExam"
          :published-results="publishedResults"
          :results-loading="resultsLoading"
          :can-edit="canEdit"
          :is-learner="room.access.learner"
          :busy="busy"
          :disabled="effectiveDisabled"
          :conflict="conflict"
          :staged-version="stagedSubmissionVersion"
          :submitted-receipt="submittedReceipt"
          @save-schedule="saveSchedule"
          @save-extra-time="
            ({ participantId, extraMinutes, expectedRevision }) =>
              updateExtraTime(participantId, extraMinutes, expectedRevision)
          "
          @stage-submission="({ file, clientId }) => stageSubmission(file, clientId)"
          @confirm-submission="confirmSubmission"
          @save-grades="({ scores, version, publish }) => saveGrades(scores, version, publish)"
          @import-grades="({ version, rows }) => importGrades(version, rows)"
          @download-submission="({ versionId, fileName }) => downloadSubmission(versionId, fileName)"
          @inspect-learner="(participantId) => loadResults({ participant: participantId })"
          @reload="
            () => {
              refresh()
              emit('reload')
            }
          "
        />
      </template>

      <template #text>
        <CourseTextExam
          v-if="activeTab === 'text'"
          :ctx="ctx"
          :room="room"
          :zone="zone"
          :disabled="effectiveDisabled"
        />
      </template>

      <template #results>
        <UCard
          :class="portalCardClass({ accent: 'yellow' })"
          :ui="{ body: 'grid min-w-0 gap-3 p-4 text-sm' }"
        >
          <h3 class="font-display text-base font-semibold">Veröffentlichte Ergebnisse</h3>
          <AsyncState v-if="resultsLoading" state="loading" variant="rows" :count="2" />
          <p v-else-if="!publishedResults?.results.length" class="text-muted">
            Noch keine veröffentlichten Ergebnisse für diesen Kurs.
          </p>
          <ul v-else class="grid gap-2">
            <li
              v-for="item in publishedResults.results"
              :key="item.run_id"
              class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline bg-surface-muted/35 p-3"
            >
              <span class="font-medium">{{ item.course }} · {{ item.title }}</span>
              <UBadge :color="item.passed ? 'success' : 'error'" variant="subtle">
                {{ item.score }} % · {{ item.passed ? 'Bestanden' : 'Nicht bestanden' }}
              </UBadge>
            </li>
          </ul>
        </UCard>
      </template>
    </UTabs>
  </div>
</template>
