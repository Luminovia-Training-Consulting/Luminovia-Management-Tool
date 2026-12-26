<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef } from 'vue'
import type { GradeImportPreviewRow } from '~/components/organisms/ExamGradeImportModal.vue'
import {
  examGradeImportHeaders,
  examGradeTemplateRows,
  examScore,
  readExamGradeImport,
  type ExamGradeImportRow,
  type ExamResults,
  type TimedExam,
} from '~/lib/course-exams'
import { portalCardClass } from '~/lib/tones'

const ExamGradeImportModal = defineAsyncComponent(
  () => import('~/components/organisms/ExamGradeImportModal.vue'),
)

const props = defineProps<{
  run: string
  exam: TimedExam
  busy: boolean
  disabled: boolean
  conflict: boolean
  learnerResults: ExamResults | null
  learnerResultsLoading: boolean
}>()

const emit = defineEmits<{
  saveGrades: [payload: { scores: Record<string, number>; version: number; publish: boolean }]
  importGrades: [payload: { version: number; rows: ExamGradeImportRow[] }]
  downloadSubmission: [payload: { versionId: string; fileName: string }]
  inspectLearner: [participantId: string]
  reload: []
}>()

const draftScores = shallowRef<Record<string, string>>({})
const draftVersion = ref<number>()
const confirmPublishOpen = ref(false)
const importOpen = ref(false)
const pendingImportRows = shallowRef<ExamGradeImportRow[]>([])
const inspectedProfile = shallowRef<{ id: string; name: string } | null>(null)

const writable = computed(
  () => props.exam.can_grade && props.exam.grading_open && !props.exam.published && !props.disabled,
)
const hasDraft = computed(() => Object.keys(draftScores.value).length > 0)
const effectiveConflict = computed(
  () => props.conflict || (draftVersion.value !== undefined && draftVersion.value !== props.exam.version),
)
const invalidScores = computed(() =>
  Object.values(draftScores.value).some((value) => !value || !examScore.safeParse(Number(value)).success),
)
const effectiveRows = computed(() =>
  props.exam.rows.map((row) => ({
    submitted: Boolean(row.submitted_at),
    score:
      row.participant_id in draftScores.value ? Number(draftScores.value[row.participant_id]) : row.score,
  })),
)
const hasCompleteGrades = computed(
  () =>
    effectiveRows.value.some((row) => row.score !== null && Number.isFinite(row.score)) &&
    effectiveRows.value.every((row) => !row.submitted || (row.score !== null && Number.isFinite(row.score))),
)
const canSave = computed(
  () => writable.value && !props.busy && !effectiveConflict.value && hasDraft.value && !invalidScores.value,
)
const canPublish = computed(
  () =>
    writable.value &&
    !props.busy &&
    !effectiveConflict.value &&
    !invalidScores.value &&
    hasCompleteGrades.value,
)
const importRoster = computed(() => props.exam.rows.filter((row) => row.grade_import_eligible === true))

function scoreInputValue(participantId: string, savedScore: number | null): string {
  return participantId in draftScores.value
    ? (draftScores.value[participantId] ?? '')
    : savedScore === null
      ? ''
      : String(savedScore)
}

function updateScore(participantId: string, savedScore: number | null, value: string | number) {
  const text = String(value ?? '')
  const next = { ...draftScores.value }
  if (text === (savedScore === null ? '' : String(savedScore))) {
    delete next[participantId]
  } else {
    next[participantId] = text
  }
  draftScores.value = next
  draftVersion.value = Object.keys(next).length ? (draftVersion.value ?? props.exam.version) : undefined
}

function parsedScoreMap(): Record<string, number> {
  return Object.fromEntries(Object.entries(draftScores.value).map(([id, value]) => [id, Number(value)]))
}

function submitDraft() {
  if (!canSave.value) return
  emit('saveGrades', {
    scores: parsedScoreMap(),
    version: draftVersion.value ?? props.exam.version,
    publish: false,
  })
}

function confirmPublish() {
  if (!canPublish.value) return
  confirmPublishOpen.value = false
  emit('saveGrades', {
    scores: parsedScoreMap(),
    version: draftVersion.value ?? props.exam.version,
    publish: true,
  })
}

function reloadGrades() {
  draftScores.value = {}
  draftVersion.value = undefined
  confirmPublishOpen.value = false
  emit('reload')
}

async function parseImportFile(file: File): Promise<GradeImportPreviewRow[]> {
  const parsed = await readExamGradeImport(file, props.run, props.exam.version, importRoster.value)
  pendingImportRows.value = parsed.map(({ participant_id, expected_score, score }) => ({
    participant_id,
    expected_score,
    score,
  }))
  return parsed.map(({ participant_id, name, expected_score, score }) => ({
    id: participant_id,
    name,
    before: expected_score === null ? null : `${expected_score}%`,
    after: `${score}%`,
  }))
}

async function commitImport(): Promise<number | undefined> {
  if (!pendingImportRows.value.length) return undefined
  emit('importGrades', { version: props.exam.version, rows: [...pendingImportRows.value] })
  return pendingImportRows.value.length
}

function openProfile(participantId: string, name: string) {
  inspectedProfile.value = { id: participantId, name }
  emit('inspectLearner', participantId)
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4 p-4 text-sm' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-semibold">
        {{ exam.can_grade ? 'Klausurbewertungen' : 'Prüfungsergebnisse' }}
      </h3>
      <UBadge v-if="exam.published" color="success" variant="subtle">Veröffentlicht</UBadge>
    </div>
    <UAlert
      v-if="exam.can_grade && !exam.grading_open"
      color="info"
      variant="subtle"
      description="Die Korrektur beginnt nach Ablauf aller individuellen Abgabefristen."
    />
    <UAlert v-if="effectiveConflict" color="error" variant="soft" role="alert">
      <template #description>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span
            >Die Klausur oder ihre Bewertungen wurden geändert. Lokale Eingaben verwerfen und neu laden.</span
          >
          <UButton color="neutral" variant="outline" size="xs" @click="reloadGrades">
            Aktuelle Bewertungen laden
          </UButton>
        </div>
      </template>
    </UAlert>
    <p v-if="!exam.rows.length" class="text-muted">
      {{ exam.can_grade ? 'Noch keine Teilnehmenden für diese Klausur.' : 'Keine Ergebnisse verfügbar.' }}
    </p>
    <form v-else class="grid gap-3" @submit.prevent="submitDraft">
      <ul class="grid gap-2">
        <li
          v-for="row in exam.rows"
          :key="row.participant_id"
          class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-hairline bg-surface-muted/40 p-3"
        >
          <div class="flex min-w-0 flex-wrap items-center gap-2">
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="px-1 font-medium"
              @click="openProfile(row.participant_id, row.name)"
            >
              {{ row.name }}
            </UButton>
            <UButton
              v-if="row.version_id"
              type="button"
              color="neutral"
              variant="outline"
              size="xs"
              icon="i-lucide-download"
              class="rounded-full"
              :disabled="busy"
              @click="
                emit('downloadSubmission', {
                  versionId: row.version_id,
                  fileName: row.file_name ?? row.name,
                })
              "
            >
              Abgabe laden
            </UButton>
            <UBadge v-else-if="!row.submitted_at" color="neutral" variant="soft">Keine Abgabe</UBadge>
          </div>
          <UFormField v-if="writable" :label="`Erreicht (%) · ${row.name}`" class="w-36">
            <UInput
              type="number"
              min="0"
              max="100"
              step="1"
              :model-value="scoreInputValue(row.participant_id, row.score)"
              :disabled="busy || effectiveConflict"
              @update:model-value="(val) => updateScore(row.participant_id, row.score, val)"
            />
          </UFormField>
          <UBadge v-else-if="row.score !== null" color="primary" variant="subtle" class="tabular-nums">
            {{ row.score }} %
          </UBadge>
        </li>
      </ul>
      <p
        v-if="writable && !effectiveConflict && (invalidScores || !hasCompleteGrades)"
        class="text-xs text-muted"
      >
        {{
          invalidScores
            ? 'Gib einen ganzen Prozentwert zwischen 0 und 100 ein.'
            : 'Vergib mindestens eine Bewertung und korrigiere alle eingereichten Klausuren vor der Veröffentlichung.'
        }}
      </p>
      <div v-if="writable" class="flex flex-wrap gap-2">
        <UButton
          type="submit"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :loading="busy"
          :disabled="!canSave"
        >
          Bewertungen speichern
        </UButton>
        <UButton
          type="button"
          color="primary"
          variant="solid"
          icon="i-lucide-send"
          class="rounded-full"
          :disabled="!canPublish"
          @click="confirmPublishOpen = true"
        >
          Bewertungen veröffentlichen
        </UButton>
        <UButton
          v-if="importRoster.length"
          type="button"
          color="neutral"
          variant="soft"
          icon="i-lucide-upload"
          class="rounded-full"
          :disabled="busy || effectiveConflict || hasDraft"
          @click="importOpen = true"
        >
          Noten importieren
        </UButton>
      </div>
    </form>

    <UModal
      v-model:open="confirmPublishOpen"
      title="Bewertungen veröffentlichen"
      description="Veröffentlichte Bewertungen sind für die jeweiligen Teilnehmenden und berechtigte Unternehmen sichtbar."
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="confirmPublishOpen = false">Abbrechen</UButton>
          <UButton
            color="primary"
            variant="solid"
            :loading="busy"
            :disabled="!canPublish"
            @click="confirmPublish"
          >
            Veröffentlichen
          </UButton>
        </div>
      </template>
    </UModal>

    <ExamGradeImportModal
      v-if="importOpen"
      v-model:open="importOpen"
      title="Klausurnoten importieren"
      description="Vergleiche die Änderungen vor dem Speichern gegen den aktuellen Prüfungsstand."
      :headers="examGradeImportHeaders"
      :file-prefix="`exam-grades-${run}`"
      :template-rows="
        (includeScores) => examGradeTemplateRows(run, exam.version, importRoster, includeScores)
      "
      :busy="busy"
      :disabled="disabled || effectiveConflict"
      :parse-file="parseImportFile"
      :commit="commitImport"
      @clear="pendingImportRows = []"
    />

    <UModal
      :open="Boolean(inspectedProfile)"
      :title="`Prüfungshistorie · ${inspectedProfile?.name ?? ''}`"
      description="Nur freigegebene Ergebnisse innerhalb deines Zugriffs."
      @update:open="(open) => !open && (inspectedProfile = null)"
    >
      <template #body>
        <p v-if="learnerResultsLoading" class="text-sm text-muted">Ergebnisse werden geladen …</p>
        <p v-else-if="!learnerResults?.results.length" class="text-sm text-muted">
          Keine veröffentlichten Ergebnisse vorhanden.
        </p>
        <div v-else class="grid gap-2 text-sm">
          <p v-if="learnerResults.average !== null" class="font-medium">
            Durchschnitt: {{ learnerResults.average.toFixed(1) }} %
          </p>
          <ul class="grid gap-1.5">
            <li
              v-for="item in learnerResults.results"
              :key="item.run_id"
              class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-hairline p-2"
            >
              <span>{{ item.course }} · {{ item.title }}</span>
              <UBadge :color="item.passed ? 'success' : 'error'" variant="subtle">
                {{ item.score }} % · {{ item.passed ? 'Bestanden' : 'Nicht bestanden' }}
              </UBadge>
            </li>
          </ul>
        </div>
      </template>
    </UModal>
  </UCard>
</template>
