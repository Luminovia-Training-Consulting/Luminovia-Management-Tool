<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import {
  eligibleImportAttempts,
  importAssignmentReviews,
  isRevisionConflict,
  parseReviewImport,
  readAssignments,
  reviewImportCsvTemplate,
  uploadAssignmentSubmission,
  writeAssignment,
  type Change,
  type Projection,
  type ReviewImportRow,
} from '~/lib/course-assignments'
import { courseTime } from '~/lib/course-library'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { downloadCourseDocument, saveBlob } from '~/lib/document-download'
import {
  acceptedFiles,
  learningSubmissionMaxBytes,
  uploadFailure,
} from '~/lib/document-upload'
import CourseAssignmentEditor from '~/components/organisms/CourseAssignmentEditor.vue'
import AssignmentGroups from '~/components/organisms/AssignmentGroups.vue'
import AssignmentAttempt from '~/components/organisms/AssignmentAttempt.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'

const props = defineProps<{
  ctx: WorkspaceContext
  room: CourseWorkspace
  zone: string
  disabled?: boolean
}>()

const route = useRoute()
const router = useRouter()

const linkedAssignment = computed(() => {
  const raw = typeof route.query.assignment === 'string' ? route.query.assignment : ''
  const parsed = z.uuid().safeParse(raw)
  return parsed.success ? parsed.data.toLowerCase() : ''
})

const selected = ref(linkedAssignment.value)
const creating = ref(false)
const offset = ref(0)
const reloadTick = ref(0)
const loading = ref(false)
const busy = ref(false)
const loadError = ref('')
const actionError = ref('')
const notice = ref('')
const editorConflict = ref(false)
const projection = shallowRef<Projection>()
const submission = shallowRef<{ file: File; key: string; version?: string }>()
const importRows = shallowRef<ReviewImportRow[]>()
const importError = ref('')
const importNotice = ref('')
const importFileName = ref('')

let activeLoad: AbortController | undefined
const actionController = new AbortController()
onScopeDispose(() => {
  activeLoad?.abort()
  actionController.abort()
})

const isStaff = computed(() => props.room.access.staff)
const isPlanningOnly = computed(
  () => !props.room.academy && props.room.access.client && !props.room.access.staff && !props.room.access.learner,
)
const isLearnerView = computed(() => !isStaff.value && !isPlanningOnly.value)
const canManage = computed(() => Boolean(projection.value?.can_manage && props.room.writable))
const detail = computed(() => (creating.value ? undefined : projection.value?.detail ?? undefined))
const roster = computed(() => props.room.roster ?? [])
const effectiveZone = computed(() => props.zone || props.room.zone || 'Europe/Berlin')
const eligibleCount = computed(() =>
  detail.value && isStaff.value
    ? eligibleImportAttempts(detail.value, props.ctx.session.user.id).length
    : 0,
)
const learnerRubric = computed(
  () => detail.value?.teams[0]?.rubric ?? detail.value?.rubric ?? [],
)
const showSubmitForm = computed(
  () =>
    !isPlanningOnly.value &&
    props.room.writable &&
    props.room.access.learner &&
    detail.value !== undefined &&
    detail.value.can_submit &&
    detail.value.version === detail.value.published_version,
)

function scopedContext(signal: AbortSignal): WorkspaceContext {
  return {
    ...props.ctx,
    signal: AbortSignal.any([props.ctx.signal, signal]),
  }
}

function syncQuery(next: string) {
  const current = typeof route.query.assignment === 'string' ? route.query.assignment.toLowerCase() : ''
  if (current === next) return
  void router.replace({
    query: {
      ...route.query,
      assignment: next || undefined,
    },
  })
}

function clearImport() {
  importRows.value = undefined
  importError.value = ''
  importNotice.value = ''
  importFileName.value = ''
}

watch(linkedAssignment, (next) => {
  if (next !== selected.value) {
    selected.value = next
    creating.value = false
    offset.value = 0
    submission.value = undefined
    editorConflict.value = false
    clearImport()
  }
})

watch(
  [
    () => props.room.id,
    () => props.ctx.session.access_token,
    selected,
    creating,
    offset,
    reloadTick,
  ],
  () => {
    activeLoad?.abort()
    const controller = new AbortController()
    activeLoad = controller
    loading.value = true
    loadError.value = ''
    const requestedKey = creating.value ? '' : selected.value
    const requestedOffset = creating.value ? 0 : offset.value
    void readAssignments(scopedContext(controller.signal), props.room, requestedKey, requestedOffset)
      .then((data) => {
        if (!controller.signal.aborted) {
          projection.value = data
          editorConflict.value = false
        }
      })
      .catch((err) => {
        if (controller.signal.aborted) return
        const code = err instanceof Error ? err.message : ''
        loadError.value =
          code === 'denied'
            ? 'Kein Zugriff auf diese Aufgabe.'
            : 'Kursaufgaben konnten nicht geladen werden.'
      })
      .finally(() => {
        if (!controller.signal.aborted) loading.value = false
      })
  },
  { immediate: true },
)

function chooseAssignment(value: string | undefined = '') {
  const next = value.trim().toLowerCase()
  creating.value = false
  offset.value = 0
  selected.value = next
  submission.value = undefined
  actionError.value = ''
  notice.value = ''
  editorConflict.value = false
  clearImport()
  syncQuery(next)
}

function startCreate() {
  creating.value = true
  offset.value = 0
  selected.value = ''
  submission.value = undefined
  actionError.value = ''
  notice.value = ''
  editorConflict.value = false
  clearImport()
  syncQuery('')
}

function refresh() {
  actionError.value = ''
  editorConflict.value = false
  reloadTick.value++
}

function describeActionError(err: unknown) {
  if (isRevisionConflict(err)) {
    editorConflict.value = true
    return 'Der Stand hat sich geändert (PT409). Bitte lade die Aufgabe neu und prüfe deine Eingaben.'
  }
  const code = typeof err === 'object' && err && 'code' in err ? err.code : undefined
  const message = err instanceof Error ? err.message : ''
  if (code === '42501' || message === 'denied') return 'Diese Aktion ist derzeit nicht erlaubt.'
  if (message === 'locked') return 'Die Gruppenmitglieder sind nach der ersten Abgabe gesperrt.'
  if (message === 'deadline') return 'Die neue Frist muss nach dem aktuellen Termin liegen.'
  if (message === 'review') return 'Bitte alle Bewertungsstufen und bei Überarbeitung ein Feedback angeben.'
  if (message === 'team') return 'Bitte Teammitglieder und Bewertungsraster prüfen.'
  if (message === 'import') return 'Die Importdaten entsprechen nicht den aktuellen Abgaben.'
  return 'Aktion nicht bestätigt. Bitte prüfe die Eingaben und lade den Stand neu.'
}

async function handleChange(change: Change) {
  const view = projection.value
  if (!view || busy.value || props.disabled) return
  busy.value = true
  actionError.value = ''
  notice.value = ''
  editorConflict.value = false
  try {
    const savedId = await writeAssignment(scopedContext(actionController.signal), props.room, view, change)
    if (actionController.signal.aborted) return
    if (change.action === 'save' && creating.value) {
      creating.value = false
      selected.value = savedId.toLowerCase()
      offset.value = 0
      syncQuery(savedId.toLowerCase())
      notice.value = 'Aufgabe als Entwurf gespeichert.'
    } else if (change.action === 'save') {
      notice.value = 'Entwurf gespeichert.'
    } else if (change.action === 'publish') {
      notice.value = 'Aufgabe veröffentlicht.'
    } else if (change.action === 'extend') {
      notice.value = 'Fristverlängerung gespeichert.'
    } else if (change.action === 'save_team') {
      notice.value = 'Gruppe gespeichert.'
    } else if (change.action === 'remove_team') {
      notice.value = 'Gruppe entfernt.'
    } else if (change.action === 'review') {
      notice.value = 'Bewertung gespeichert.'
    } else if (change.action === 'submit') {
      submission.value = undefined
      notice.value = 'Abgabe eingereicht.'
    }
    reloadTick.value++
  } catch (err) {
    if (!actionController.signal.aborted) actionError.value = describeActionError(err)
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}

function selectSubmissionFile(file: File) {
  if (busy.value || props.disabled) return
  actionError.value = ''
  notice.value = ''
  submission.value = { file, key: crypto.randomUUID() }
}

async function submitAttempt() {
  const task = detail.value
  const view = projection.value
  const pending = submission.value
  if (!task || !view || !pending || busy.value || props.disabled || !showSubmitForm.value) return
  busy.value = true
  actionError.value = ''
  notice.value = ''
  let uploading = false
  try {
    let version = pending.version
    if (!version) {
      uploading = true
      version = await uploadAssignmentSubmission(
        scopedContext(actionController.signal),
        props.room,
        task.assignment_id,
        pending.file,
        pending.key,
      )
      if (actionController.signal.aborted) return
      submission.value = { ...pending, version }
      uploading = false
    }
    await writeAssignment(scopedContext(actionController.signal), props.room, view, {
      action: 'submit',
      version,
    })
    if (actionController.signal.aborted) return
    submission.value = undefined
    notice.value = 'Abgabe eingereicht.'
    reloadTick.value++
  } catch (err) {
    if (actionController.signal.aborted) return
    actionError.value = uploading
      ? uploadFailure(err, learningSubmissionMaxBytes / (1024 * 1024))
      : describeActionError(err)
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}

async function downloadAttempt(versionId: string | null, fileName: string) {
  if (!versionId || busy.value || props.disabled) return
  busy.value = true
  actionError.value = ''
  try {
    await downloadCourseDocument({
      ...scopedContext(actionController.signal),
      courseDocument: { kind: 'participant_submission', id: props.room.id, version_id: versionId },
      name: fileName,
    })
  } catch {
    if (!actionController.signal.aborted)
      actionError.value = 'Die Abgabedatei konnte nicht heruntergeladen werden.'
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}

function downloadTemplate() {
  const task = detail.value
  if (!task || !isStaff.value) return
  const csv = reviewImportCsvTemplate(props.room.id, task, props.ctx.session.user.id)
  saveBlob(new Blob([csv], { type: 'text/csv;charset=utf-8' }), `assignment-grades-${task.assignment_id}.csv`)
}

async function loadImportFile(file: File) {
  const task = detail.value
  if (!task || !isStaff.value) return
  clearImport()
  importFileName.value = file.name
  try {
    const raw = await file.text()
    const rows = parseReviewImport(raw, props.room.id, task, props.ctx.session.user.id)
    if (!rows.length) {
      importError.value = 'Keine geänderten oder importierbaren Bewertungen in der Datei gefunden.'
      return
    }
    importRows.value = rows
  } catch {
    importError.value =
      'Importdatei ungültig. Prüfe Format (CSV/JSON), IDs, Bewertungsraster-Version, Review-Version und Punktzahlen.'
  }
}

async function runImport() {
  const view = projection.value
  const rows = importRows.value
  if (!view || !rows?.length || busy.value || props.disabled || !isStaff.value) return
  busy.value = true
  importError.value = ''
  importNotice.value = ''
  actionError.value = ''
  try {
    const receipt = await importAssignmentReviews(
      scopedContext(actionController.signal),
      props.room,
      view,
      rows,
    )
    if (actionController.signal.aborted) return
    importRows.value = undefined
    importNotice.value = `${receipt.imported} Bewertung(en) als Entwurf importiert.`
    reloadTick.value++
  } catch (err) {
    if (!actionController.signal.aborted) importError.value = describeActionError(err)
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <Card id="course-assignments" class="grid min-w-0 gap-4 p-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="text-base font-semibold">Kursaufgaben</h3>
      <Button variant="outline" size="sm" :disabled="loading || busy" @click="refresh"
        >Aufgaben aktualisieren</Button
      >
    </div>

    <p v-if="!room.writable" class="text-xs text-muted-foreground">
      Aufgaben sind derzeit schreibgeschützt.
    </p>
    <p v-if="isPlanningOnly" class="text-xs text-muted-foreground">
      Plane Kursaufgaben und Fristen. Das Lehrteam bearbeitet die Abgaben und Bewertungen.
    </p>
    <p v-if="notice" role="status" class="text-success">{{ notice }}</p>
    <p v-if="actionError" role="alert" class="text-danger">{{ actionError }}</p>
    <p v-if="loading" role="status" class="text-muted-foreground">Aufgaben werden geladen …</p>
    <div v-if="loadError" role="alert" class="grid gap-2">
      <p class="text-danger">{{ loadError }}</p>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" size="sm" @click="refresh">Erneut versuchen</Button>
        <Button v-if="selected" variant="ghost" size="sm" @click="chooseAssignment('')"
          >Alle Aufgaben anzeigen</Button
        >
      </div>
    </div>

    <template v-if="projection">
      <div class="flex flex-wrap items-end gap-2">
        <label v-if="projection.assignments.length" class="grid min-w-0 flex-1 gap-1">
          Aufgabe auswählen
          <Select
            :model-value="creating ? '' : selected"
            :disabled="busy || disabled"
            @update:model-value="chooseAssignment"
          >
            <option value="">Aufgabe auswählen</option>
            <option v-for="item in projection.assignments" :key="item.id" :value="item.id">
              {{ item.title }} · {{ item.published_version ? `v${item.published_version}` : 'Entwurf' }}
            </option>
          </Select>
        </label>
        <Button
          v-if="canManage"
          variant="secondary"
          :disabled="busy || disabled"
          @click="startCreate"
          >Neue Aufgabe</Button
        >
      </div>

      <p v-if="!projection.assignments.length && !creating" class="text-muted-foreground">
        Es sind keine Aufgaben verfügbar.
      </p>

      <CourseAssignmentEditor
        v-if="canManage && creating"
        :zone="effectiveZone"
        :disabled="busy || !!disabled"
        :conflict="editorConflict"
        @change="handleChange"
        @cancel="creating = false"
        @reload="refresh"
      />

      <template v-else-if="detail">
        <div class="grid gap-1 border-t pt-3 wrap-anywhere">
          <h4 class="text-base font-semibold">{{ detail.title }}</h4>
          <p class="whitespace-pre-wrap">{{ detail.instructions }}</p>
          <p class="text-xs text-muted-foreground">
            Abgabefrist ({{ effectiveZone }}): {{ courseTime(detail.effective_due_at, effectiveZone) }}
          </p>
          <p v-if="detail.published_version" class="text-xs text-muted-foreground">
            Version {{ detail.published_version }} veröffentlicht
          </p>
        </div>

        <CourseAssignmentEditor
          v-if="canManage"
          :task="detail"
          :zone="effectiveZone"
          :disabled="busy || !!disabled"
          :conflict="editorConflict"
          @change="handleChange"
          @cancel="chooseAssignment('')"
          @reload="refresh"
        />

        <AssignmentGroups
          v-if="canManage && (isStaff || isPlanningOnly)"
          :task="detail"
          :zone="effectiveZone"
          :roster="roster"
          :staff="isStaff"
          :actor="ctx.session.user.id"
          :disabled="busy || !!disabled"
          @change="handleChange"
        />

        <div
          v-if="isLearnerView && detail.teams[0]"
          role="status"
          class="grid gap-1 rounded-lg border bg-muted p-3 text-xs"
        >
          <strong>Team {{ detail.teams[0].title }}</strong>
          <span>Dein Team teilt sich die Abgaben und Rückmeldungen.</span>
          <span v-if="detail.teams[0].max_attempts != null">
            Maximale Versuche für das Team: {{ detail.teams[0].max_attempts }}
          </span>
        </div>

        <details v-if="isLearnerView && learnerRubric.length" class="rounded-lg border p-3">
          <summary class="cursor-pointer font-semibold">Bewertungsraster</summary>
          <ul class="mt-2 grid gap-2">
            <li v-for="criterion in learnerRubric" :key="criterion.label" class="grid gap-1">
              <strong>{{ criterion.label }}</strong>
              <ul class="grid gap-0.5 pl-4 text-xs text-muted-foreground">
                <li v-for="level in criterion.levels" :key="level.points">
                  {{ level.label }} · {{ level.points }} Punkte
                </li>
              </ul>
            </li>
          </ul>
        </details>

        <form v-if="showSubmitForm" class="grid min-w-0 gap-3 border-t pt-3" @submit.prevent="submitAttempt">
          <h4 class="font-semibold">Aufgabe abgeben</h4>
          <p class="text-xs text-muted-foreground">Maximal 10 MiB. Erlaubte Formate: PDF, Bilder, TXT, Office.</p>
          <FilePicker
            label="Abgabedatei auswählen"
            :accept="acceptedFiles"
            :disabled="busy || disabled"
            @select="selectSubmissionFile"
          />
          <p v-if="submission" class="wrap-anywhere text-xs text-muted-foreground">
            {{ submission.file.name }}{{ submission.version ? ' · Hochgeladen' : '' }}
          </p>
          <Button type="submit" class="justify-self-start" :disabled="busy || disabled || !submission">
            {{ submission?.version ? 'Abgabe erneut einreichen' : 'Hochladen und abgeben' }}
          </Button>
        </form>
        <p v-else-if="isLearnerView && room.writable" class="text-xs text-muted-foreground">
          Diese Aufgabe kann derzeit nicht abgegeben werden.
        </p>

        <details v-if="isStaff && canManage && detail.attempts.length" class="rounded-lg border p-3">
          <summary class="cursor-pointer font-semibold">Bewertungen importieren (CSV/JSON)</summary>
          <div class="mt-3 grid min-w-0 gap-3">
            <p class="text-xs text-muted-foreground">
              Importiert maximal 25 Bewertungsentwürfe für diese Seite ({{ eligibleCount }} geeignet).
            </p>
            <div class="flex flex-wrap gap-2">
              <Button variant="outline" size="sm" :disabled="busy || disabled || !eligibleCount" @click="downloadTemplate"
                >CSV-Vorlage laden</Button
              >
            </div>
            <FilePicker
              label="CSV- oder JSON-Datei für Bewertungsimport auswählen"
              accept=".csv,.json,text/csv,application/json"
              :disabled="busy || disabled || !eligibleCount"
              @select="loadImportFile"
            />
            <p v-if="importFileName" class="text-xs text-muted-foreground wrap-anywhere">{{ importFileName }}</p>
            <p v-if="importError" role="alert" class="text-danger">{{ importError }}</p>
            <p v-if="importNotice" role="status" class="text-success">{{ importNotice }}</p>
            <template v-if="importRows?.length">
              <p class="text-xs">{{ importRows.length }} Bewertung(en) geprüft und bereit zum Import.</p>
              <Button size="sm" class="justify-self-start" :disabled="busy || disabled" @click="runImport"
                >Bewertungen importieren</Button
              >
            </template>
          </div>
        </details>

        <section v-if="!isPlanningOnly" class="grid min-w-0 gap-3 border-t pt-3">
          <h4 class="font-semibold">Abgaben</h4>
          <p v-if="!detail.attempts.length" class="text-muted-foreground">
            Für diese Aufgabe liegen keine Abgaben vor.
          </p>
          <div v-else class="grid gap-3">
            <AssignmentAttempt
              v-for="attempt in detail.attempts"
              :key="attempt.id"
              :row="attempt"
              :zone="effectiveZone"
              :review="isStaff && canManage && attempt.user_id !== ctx.session.user.id"
              :disabled="busy || !!disabled"
              @change="handleChange"
              @download="downloadAttempt(attempt.file_version_id, attempt.file_name)"
            />
          </div>
          <div class="flex flex-wrap gap-2">
            <Button
              v-if="offset > 0"
              variant="outline"
              size="sm"
              :disabled="busy || loading"
              @click="offset = Math.max(0, offset - 25)"
              >Vorherige</Button
            >
            <Button
              v-if="detail.attempts.length === 25"
              variant="outline"
              size="sm"
              :disabled="busy || loading"
              @click="offset += 25"
              >Nächste</Button
            >
          </div>
        </section>
      </template>
    </template>
  </Card>
</template>
