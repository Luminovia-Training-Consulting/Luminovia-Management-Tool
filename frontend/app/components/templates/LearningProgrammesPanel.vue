<script setup lang="ts">
import { useToast } from '#imports'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import LearningProgrammeDetailSteps from '~/components/organisms/LearningProgrammeDetailSteps.vue'
import LearningProgrammeReports from '~/components/organisms/LearningProgrammeReports.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  enrolLearningProgram,
  loadLearningProgramClassProgress,
  loadLearningProgramCohortGrades,
  loadLearningProgramGradeReport,
  loadLearningPrograms,
  saveLearningProgram,
  setLearningProgramPathException,
  startLearningProgramCourse,
  type LearningProgramsDirectory,
  type ProgramClassProgress,
  type ProgramCohortGrades,
  type ProgramGradeReport,
} from '~/lib/learning-programmes'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const LearningProgrammeFormModal = defineAsyncComponent(
  () => import('~/components/organisms/LearningProgrammeFormModal.vue'),
)

const emit = defineEmits<{ openCourse: [courseId: string] }>()
const client = usePortal()
const { session } = usePortalAuth()
const toast = useToast()

const directory = shallowRef<LearningProgramsDirectory | null>(null)
const state = ref<'loading' | 'ready' | 'denied' | 'unavailable'>('loading')
const selectedProgramId = ref<string | null>(null)
const search = ref('')
const busy = ref(false)
const error = ref('')
const formOpen = ref(false)
const editing = ref(false)
const selectedCandidate = ref('')
const classProgress = shallowRef<ProgramClassProgress[] | null>(null)
const ownReport = shallowRef<ProgramGradeReport | null>(null)
const cohortGrades = shallowRef<ProgramCohortGrades | null>(null)
let controller: AbortController | undefined

function resetController() {
  controller?.abort()
  controller = new AbortController()
  return controller.signal
}
onScopeDispose(() => controller?.abort())

function makeCtx(signal: AbortSignal) {
  if (!client || !session.value) return undefined
  return { client, session: session.value, signal }
}

function clearReports() {
  classProgress.value = null
  ownReport.value = null
  cohortGrades.value = null
}

async function load(programId: string | null = selectedProgramId.value) {
  const signal = resetController()
  const ctx = makeCtx(signal)
  if (!ctx) {
    state.value = 'denied'
    return
  }
  state.value = 'loading'
  error.value = ''
  clearReports()
  try {
    const data = await loadLearningPrograms(ctx, { programId, search: search.value })
    if (signal.aborted) return
    directory.value = data
    selectedProgramId.value = data.detail?.id ?? programId
    state.value = 'ready'
  } catch {
    if (!signal.aborted) {
      error.value = 'Lernprogramme konnten nicht geladen werden.'
      state.value = 'unavailable'
    }
  }
}

watch(
  () => session.value?.user.id,
  () => void load(null),
  { immediate: true },
)

const detail = computed(() => directory.value?.detail ?? null)
const candidateItems = computed<PortalSelectItem[]>(() =>
  (directory.value?.candidates ?? []).map((item) =>
    selectItem(item.reference ? `${item.name} (${item.reference})` : item.name, item.id),
  ),
)
const editInitial = computed(() => {
  if (!editing.value || !detail.value) return undefined
  return {
    id: detail.value.id,
    organisationId: detail.value.organisation_id,
    title: detail.value.title,
    description: detail.value.description,
    sequential: detail.value.sequential,
    courseIds: (detail.value.steps ?? []).map((step) => step.course_id).filter((id): id is string => !!id),
    archived: detail.value.archived,
    expectedVersion: detail.value.version,
  }
})

async function runAction(action: (signal: AbortSignal) => Promise<void>, successTitle: string) {
  if (busy.value) return
  const signal = resetController()
  busy.value = true
  error.value = ''
  try {
    await action(signal)
    if (signal.aborted) return
    toast.add({ title: successTitle, color: 'success' })
  } catch {
    if (!signal.aborted) {
      error.value = 'Aktion konnte nicht ausgeführt werden. Bitte Eingaben und Berechtigung prüfen.'
      toast.add({ title: 'Fehler beim Speichern', description: error.value, color: 'error' })
    }
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

function openCreate() {
  editing.value = false
  formOpen.value = true
}
function openEdit() {
  editing.value = true
  formOpen.value = true
}

function onSaveProgram(payload: Parameters<typeof saveLearningProgram>[1]) {
  void runAction(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    const id = await saveLearningProgram(ctx, payload)
    formOpen.value = false
    await load(id)
  }, 'Lernprogramm gespeichert.')
}

function onEnrolCandidate() {
  if (!detail.value || !selectedCandidate.value) return
  const program = detail.value
  const userId = selectedCandidate.value
  void runAction(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await enrolLearningProgram(ctx, { programId: program.id, userId, expectedVersion: program.version })
    selectedCandidate.value = ''
    await load(program.id)
  }, 'Teilnehmende Person eingeschrieben.')
}

function onStartCourse(courseId: string) {
  if (!detail.value) return
  const programId = detail.value.id
  void runAction(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await startLearningProgramCourse(ctx, { programId, courseId })
    await load(programId)
  }, 'Kurs im Lernprogramm gestartet.')
}

function onApplyException(target: {
  participantId: string
  position: number
  active: boolean
  rev: number
  reason: string
}) {
  if (!detail.value) return
  const programId = detail.value.id
  void runAction(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    await setLearningProgramPathException(ctx, {
      programId,
      participantId: target.participantId,
      position: target.position,
      active: target.active,
      reason: target.reason,
      expectedRevision: target.rev,
    })
    await load(programId)
  }, 'Voraussetzungsausnahme aktualisiert.')
}

function onLoadClasses() {
  if (!detail.value) return
  const id = detail.value.id
  void runAction(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    classProgress.value = await loadLearningProgramClassProgress(ctx, id)
  }, 'Klassenfortschritt aktualisiert.')
}
function onLoadOwnGrades() {
  if (!detail.value) return
  const id = detail.value.id
  void runAction(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    ownReport.value = await loadLearningProgramGradeReport(ctx, id, null)
  }, 'Notenbericht geladen.')
}
function onLoadCohort(term: string, nextOffset: number) {
  if (!detail.value) return
  const id = detail.value.id
  void runAction(async (signal) => {
    const ctx = makeCtx(signal)
    if (!ctx) return
    cohortGrades.value = await loadLearningProgramCohortGrades(ctx, id, term, nextOffset)
  }, 'Kohorten-Noten geladen.')
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <AsyncState v-if="state === 'loading' && !directory" state="loading" variant="rows" :count="3" />
    <AsyncState v-else-if="state === 'denied'" state="denied" />
    <AsyncState v-else-if="state === 'unavailable' && !directory" state="unavailable" @retry="load()" />
    <template v-else-if="directory">
      <UCard :class="[portalCardClass({ accent: 'blue' }), 'min-w-0']" :ui="{ body: 'grid gap-3 p-4' }">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display flex items-center gap-2 font-semibold">
            <UIcon name="i-lucide-route" class="size-4 text-tone" aria-hidden="true" />
            Lernprogramme
          </h3>
          <UButton
            v-if="directory.writable && directory.organisations.length"
            size="sm"
            color="primary"
            variant="soft"
            icon="i-lucide-plus"
            @click="openCreate"
          >
            Neues Programm
          </UButton>
        </div>
        <div v-if="directory.programs.length" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
          <UButton
            v-for="program in directory.programs"
            :key="program.id"
            :color="detail?.id === program.id ? 'primary' : 'neutral'"
            :variant="detail?.id === program.id ? 'soft' : 'outline'"
            class="justify-between text-left"
            @click="load(program.id)"
          >
            <span class="min-w-0 truncate">{{ program.title }}</span>
            <UBadge v-if="program.archived" color="neutral" variant="outline">Archiv</UBadge>
          </UButton>
        </div>
        <AsyncState v-else state="empty" message="Noch keine Lernprogramme vorhanden." />
      </UCard>

      <UCard
        v-if="detail"
        :class="[portalCardClass({ accent: 'mint' }), 'min-w-0']"
        :ui="{ body: 'grid gap-4 p-4' }"
      >
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="grid gap-1">
            <h3 class="font-display text-lg font-semibold">{{ detail.title }}</h3>
            <p class="text-xs text-muted">{{ detail.organisation_name }} · Version {{ detail.version }}</p>
            <p v-if="detail.description" class="text-sm whitespace-pre-wrap">{{ detail.description }}</p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <UBadge color="neutral" variant="outline">
              {{ detail.sequential ? 'Sequenziell' : 'Frei kombinierbar' }}
            </UBadge>
            <UBadge v-if="detail.archived" color="warning" variant="subtle">Archiviert</UBadge>
            <UButton
              v-if="detail.can_write"
              size="xs"
              color="neutral"
              variant="outline"
              icon="i-lucide-pencil"
              @click="openEdit"
            >
              Bearbeiten
            </UButton>
          </div>
        </div>

        <div v-if="detail.manage && directory.candidates.length" class="flex flex-wrap items-end gap-2">
          <UFormField label="Teilnehmende Person einschreiben" class="min-w-56 flex-1">
            <USelect
              :model-value="selectedCandidate"
              :items="candidateItems"
              value-key="value"
              label-key="label"
              placeholder="Person wählen …"
              class="w-full"
              @update:model-value="selectedCandidate = fromSelectValue($event)"
            />
          </UFormField>
          <UButton
            color="primary"
            variant="soft"
            :disabled="busy || !selectedCandidate"
            @click="onEnrolCandidate"
          >
            Einschreiben
          </UButton>
        </div>

        <LearningProgrammeDetailSteps
          :detail="detail"
          :writable="directory.writable"
          :busy="busy"
          @start-course="onStartCourse"
          @open-course="emit('openCourse', $event)"
          @apply-exception="onApplyException"
        />

        <LearningProgrammeReports
          :can-read-grades="detail.can_read_grades"
          :can-manage-classes="detail.manage"
          :busy="busy"
          :class-progress="classProgress"
          :own-report="ownReport"
          :cohort-grades="cohortGrades"
          @load-classes="onLoadClasses"
          @load-own-grades="onLoadOwnGrades"
          @load-cohort="onLoadCohort"
        />
      </UCard>

      <LearningProgrammeFormModal
        v-if="formOpen"
        v-model:open="formOpen"
        :busy="busy"
        :organisations="directory.organisations"
        :courses="directory.courses"
        :initial="editInitial"
        @save="onSaveProgram"
      />
    </template>
  </section>
</template>
