<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import type { Installation } from '~/lib/installation'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseResourceList from '~/components/organisms/CourseResourceList.vue'
import CourseClassroom from '~/components/organisms/CourseClassroom.vue'
import CourseAttendance from './CourseAttendance.vue'
import CourseProgress from './CourseProgress.vue'
import CourseGradebook from './CourseGradebook.vue'
import CourseCloseout from './CourseCloseout.vue'
import CourseStudio from './CourseStudio.vue'
import CourseAssignments from './CourseAssignments.vue'
import CourseSubmissions from './CourseSubmissions.vue'
import AcademyPlanning from './AcademyPlanning.vue'
import CourseSeriesRevision from './CourseSeriesRevision.vue'
import { z } from 'zod'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { courseFailure, type CourseFailure } from '~/lib/course-library'
import { acceptedFiles, uploadFailure } from '~/lib/document-upload'
import {
  readWorkspace,
  changeClassroom,
  type ClassroomChange,
  reviewedVersions,
  type ReviewedVersion,
  mayShare,
  changeMaterial,
  downloadMaterial,
  uploadMaterial,
  shareMaterial,
  audienceLabels,
  type Audience,
  type CourseWorkspace,
  type WorkspaceContext,
} from '~/lib/course-workspace'

const props = defineProps<{
  run: string
  company: boolean
  teaching: boolean
  zone: string | null
  standalone?: boolean
  installation?: Installation
  section?: 'teaching' | 'materials' | 'assignments' | 'submissions'
}>()
const locked = ref(false)
const client = usePortal()
const { session, permissions } = usePortalAuth()
const config = useRuntimeConfig().public
let ctx: WorkspaceContext | undefined
const workspace = shallowRef<CourseWorkspace | null>()
const state = ref<CourseFailure | 'loading'>('loading')
const busy = ref(false)
const retry = ref(0)
const notice = ref('')
const error = ref('')
const removing = ref('')
const audience = ref<Audience>('staff')
const category = ref<'material' | 'report'>('material')
const upload = shallowRef<{ file: File; key: string; version?: string }>()
const reviewed = shallowRef<ReviewedVersion[]>()
const chosen = ref('')
const groups = computed(() => {
  const rows = workspace.value?.resources ?? []
  return [
    {
      title: 'Lehrmaterial',
      items: rows.filter(
        (r) => r.category === 'material' && (r.audience === 'staff' || r.audience === 'client'),
      ),
    },
    {
      title: 'Lernmaterial',
      items: rows.filter(
        (r) => r.category === 'material' && (r.audience === 'participants' || r.audience === 'all'),
      ),
    },
    { title: 'Berichte', items: rows.filter((r) => r.category === 'report') },
  ].filter((group) => group.items.length)
})
watch(
  [() => props.run, () => session.value?.access_token, () => permissions.value.join(','), retry],
  (_, old, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    ctx = undefined
    workspace.value = upload.value = undefined
    reviewed.value = undefined
    chosen.value = ''
    removing.value = error.value = ''
    if (
      old[0] !== props.run ||
      old[1] !== session.value?.access_token ||
      old[2] !== permissions.value.join(',')
    )
      notice.value = ''
    category.value = 'material'
    audience.value = 'staff'
    busy.value = false
    locked.value = false
    state.value = 'loading'
    if (!client || !session.value) {
      state.value = 'denied'
      return
    }
    const signal = controller.signal
    ctx = { client, session: session.value, run: props.run, config, signal, installation: props.installation }
    void readWorkspace(ctx)
      .then((data) => {
        if (!signal.aborted) workspace.value = data
      })
      .catch((err) => {
        if (!signal.aborted)
          state.value = err instanceof Error && err.message === 'denied' ? 'denied' : courseFailure(err)
      })
  },
  { immediate: true, flush: 'sync' },
)
function select(file: File) {
  if (!busy.value) upload.value = { file, key: crypto.randomUUID() }
}
function refresh() {
  notice.value = ''
  retry.value++
}
async function teach(action: ClassroomChange) {
  const scope = ctx
  const current = workspace.value
  if (!scope || !current || busy.value || locked.value || !props.teaching) return
  busy.value = true
  notice.value = error.value = ''
  try {
    await changeClassroom(scope, current, action)
    if (scope.signal.aborted) return
    notice.value = 'Änderung gespeichert.'
    retry.value++
  } catch (err) {
    if (scope.signal.aborted) return
    const code = typeof err === 'object' && err && 'code' in err ? err.code : undefined
    if (err instanceof Error && err.message === 'invalid_url')
      error.value = 'Bitte eine gültige HTTPS-Adresse ohne eingebettete Zugangsdaten eingeben.'
    else if (code === '22023' || code === 'PT400') error.value = 'Bitte Eingaben und Termin prüfen.'
    else {
      locked.value = true
      error.value =
        courseFailure(err) === 'denied'
          ? 'Keine Berechtigung für diese Änderung.'
          : code === 'PT409' || code === '40001'
            ? 'Der Kurs wurde geändert. Bitte neu laden.'
            : err instanceof z.ZodError
              ? 'Die Antwort konnte nicht bestätigt werden. Bitte neu laden.'
              : 'Änderung nicht bestätigt. Bitte den aktuellen Stand neu laden.'
    }
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}
async function switchSource() {
  const scope = ctx
  const current = workspace.value
  if (!scope || !current || busy.value) return
  error.value = notice.value = chosen.value = ''
  if (reviewed.value) {
    reviewed.value = undefined
    return
  }
  busy.value = true
  try {
    const options = await reviewedVersions(scope, current)
    if (!scope.signal.aborted) reviewed.value = options
  } catch {
    if (!scope.signal.aborted) error.value = 'Geprüfte Dateiversionen konnten nicht geladen werden.'
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}
async function execute(action: 'download' | 'resource_remove' | 'resource_acknowledge' | 'share', id = '') {
  const scope = ctx
  const current = workspace.value
  if (!scope || !current || busy.value || (action === 'resource_remove' && removing.value !== id)) return
  busy.value = true
  error.value = notice.value = ''
  let uploading = false
  try {
    if (action === 'download') {
      await downloadMaterial(scope, current, id)
      return
    }
    if (action === 'share') {
      if (!props.company) return
      const input = upload.value
      let version = reviewed.value
        ? reviewed.value.find((row) => row.id === chosen.value)?.id
        : input?.version
      if (!version) {
        if (!input || reviewed.value) return
        uploading = true
        version = await uploadMaterial(scope, current, input.file, input.key)
        scope.signal.throwIfAborted()
        upload.value = { ...input, version }
        uploading = false
      }
      await shareMaterial(scope, current, version, audience.value, category.value)
      scope.signal.throwIfAborted()
      notice.value = 'Datei freigegeben.'
    } else {
      await changeMaterial(scope, current, id, action)
      scope.signal.throwIfAborted()
      notice.value = action === 'resource_remove' ? 'Freigabe aufgehoben.' : 'Als gelesen markiert.'
    }
    if (!scope.signal.aborted) retry.value++
  } catch (err) {
    if (scope.signal.aborted) return
    error.value = uploading
      ? uploadFailure(err)
      : courseFailure(err) === 'denied'
        ? 'Keine Berechtigung für diese Aktion.'
        : action === 'download'
          ? 'Die Datei konnte nicht sicher heruntergeladen werden.'
          : action === 'share'
            ? 'Die Freigabe wurde nicht bestätigt. Bitte prüfe die Dateiliste.'
            : 'Änderung nicht bestätigt. Bitte die Liste aktualisieren.'
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <div class="grid min-w-0 gap-4 text-sm">
    <h2 v-if="standalone && workspace?.title" class="wrap-anywhere text-xl font-semibold">
      {{ workspace.title }}
    </h2>
    <details v-if="standalone && (workspace?.description || workspace?.syllabus)" class="wrap-anywhere">
      <summary class="cursor-pointer font-semibold">Kursinhalte</summary>
      <p class="whitespace-pre-wrap">{{ workspace.description }}</p>
      <p class="whitespace-pre-wrap">{{ workspace.syllabus }}</p>
    </details>
    <p v-if="notice" role="status" class="text-success">{{ notice }}</p>
    <AsyncState v-if="workspace === undefined" :state="state" @retry="retry++" />
    <p v-else-if="workspace === null" role="status" class="text-muted-foreground">
      Das LMS ist für diese Installation deaktiviert. Kursdaten, Termine und Aufträge bleiben verfügbar.
    </p>
    <template v-else-if="section === 'assignments'">
      <p v-if="!workspace.lms" class="text-muted-foreground">
        Das LMS ist für diesen Kurs deaktiviert. Aufgaben sind nicht verfügbar.
      </p>
      <p
        v-else-if="
          !(workspace.access.staff || workspace.access.learner || (!workspace.academy && workspace.access.client))
        "
        class="text-muted-foreground"
      >
        Kein Zugriff auf die Kursaufgaben.
      </p>
      <CourseAssignments
        v-else-if="ctx"
        :ctx="ctx"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
        :disabled="busy || locked"
      />
    </template>
    <template v-else-if="section === 'submissions'">
      <p v-if="!workspace.lms" class="text-muted-foreground">
        Das LMS ist für diesen Kurs deaktiviert. Abgaben sind nicht verfügbar.
      </p>
      <p
        v-else-if="
          !(workspace.access.staff || workspace.access.learner || (!workspace.academy && workspace.access.client))
        "
        class="text-muted-foreground"
      >
        Kein Zugriff auf die Kursabgaben.
      </p>
      <CourseSubmissions
        v-else-if="ctx"
        :ctx="ctx"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? null"
        :disabled="busy || locked"
      />
    </template>
    <template v-else-if="teaching">
      <p v-if="busy" role="status">Änderung wird gespeichert …</p>
      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
      <AcademyPlanning
        v-if="workspace.academy && workspace.access.manager"
        :room="workspace"
        :disabled="busy || locked"
        @reload="refresh"
      />
      <CourseSeriesRevision v-if="workspace.academy && workspace.access.manager && workspace.writable" :run="run" :disabled="busy || locked" @changed="refresh"/>
      <CourseStudio
        v-if="(workspace.academy || workspace.lms) && (workspace.access.learner || workspace.access.staff)"
        :room="workspace"
        :disabled="busy || locked"
        @download="execute('download', $event)"
      />
      <CourseClassroom
        v-if="!workspace.academy || workspace.lms"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? null"
        :busy="busy"
        :locked="locked || !workspace.writable"
        @change="teach"
      />
      <CourseProgress
        v-if="
          workspace.lms &&
          ctx &&
          (workspace.access.learner || workspace.exams?.required || workspace.exams?.documents.length)
        "
        :room="workspace"
        :ctx="ctx"
        :disabled="busy || locked"
        @reload="refresh"
      />
      <CourseAssignments
        v-if="
          !section &&
          workspace.lms &&
          ctx &&
          (workspace.access.staff || workspace.access.learner || (!workspace.academy && workspace.access.client))
        "
        :ctx="ctx"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
        :disabled="busy || locked"
      />
      <CourseSubmissions
        v-if="
          !section &&
          workspace.lms &&
          ctx &&
          (workspace.access.staff || workspace.access.learner || (!workspace.academy && workspace.access.client))
        "
        :ctx="ctx"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? null"
        :disabled="busy || locked"
      />
      <CourseCloseout
        v-if="!workspace.academy && workspace.lms && workspace.access.manager && permissions.includes('courses.manage') && ctx"
        :key="run"
        :ctx="{ ...ctx, permissions }"
        :run="run"
        :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
      />
      <CourseGradebook
        v-if="workspace.lms && (workspace.access.staff || workspace.access.learner)"
        :room="workspace"
      />
      <CourseAttendance
        v-if="workspace.registerSessions.length"
        @download="execute('download', $event)"
        :room="workspace"
        :zone="zone ?? workspace.zone ?? null"
      />
      <Button variant="outline" :disabled="busy" @click="refresh">Unterricht aktualisieren</Button>
    </template>
    <template v-else>
      <p v-if="!workspace.lms && !workspace.academy" class="text-xs text-muted-foreground">
        Das LMS ist für diesen Kurs deaktiviert. Hier siehst du die für dich freigegebenen Kursmaterialien.
      </p>
      <p v-if="busy" role="status">Anfrage wird verarbeitet …</p>
      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
      <p v-if="!groups.length" class="text-muted-foreground">Keine Kursmaterialien freigegeben.</p>
      <CourseResourceList
        v-for="group in groups"
        :key="group.title"
        v-bind="group"
        v-model:removing="removing"
        :busy="busy"
        :acknowledge="workspace.lms && workspace.writable && (workspace.academy || mayShare(workspace))"
        :read-only="!workspace.writable || (workspace.academy && !mayShare(workspace))"
        @download="execute('download', $event)"
        @ack="execute('resource_acknowledge', $event)"
        @remove="execute('resource_remove', $event)"
      />
      <p v-if="mayShare(workspace) && !company" class="text-muted-foreground">
        Für Materialfreigaben muss der Durchführung eine Firma zugeordnet sein.
      </p>
      <form
        v-if="mayShare(workspace) && company"
        class="grid min-w-0 gap-3 border-t border-hairline pt-4"
        @submit.prevent="execute('share')"
      >
        <h3 class="font-semibold">Material freigeben</h3>
        <Button
          v-if="!workspace.academy && workspace.access.manager && !upload?.version"
          variant="outline"
          :disabled="busy"
          @click="switchSource"
          >{{ reviewed ? 'Neue Datei hochladen' : 'Geprüfte Datei auswählen' }}</Button
        >
        <template v-if="reviewed">
          <label v-if="reviewed.length" class="grid min-w-0 gap-1"
            >Geprüfte Version
            <Select v-model="chosen" :disabled="busy" required>
              <option value="">Datei auswählen</option>
              <option v-for="row in reviewed" :key="row.id" :value="row.id">
                {{ row.name }} · Version {{ row.version }}
              </option>
            </Select>
          </label>
          <p v-else class="text-muted-foreground">Keine geprüften Dateien verfügbar.</p>
        </template>
        <FilePicker
          v-else
          label="Kursdatei auswählen"
          :accept="acceptedFiles"
          :disabled="busy"
          @select="select"
        />
        <p v-if="upload && !reviewed" class="wrap-anywhere">
          {{ upload.file.name }} {{ upload.version ? '· Hochgeladen' : '' }}
        </p>
        <label class="grid min-w-0 gap-1"
          >Sichtbar für
          <Select v-model="audience" :disabled="busy || !!upload?.version">
            <option v-for="(label, key) in audienceLabels" :key="key" :value="key">{{ label }}</option>
          </Select>
        </label>
        <label v-if="workspace.lms" class="grid gap-1"
          >Kategorie
          <Select v-model="category" :disabled="busy || !!upload?.version">
            <option value="material">Material</option>
            <option value="report">Bericht</option>
          </Select>
        </label>
        <Button type="submit" :disabled="busy || (reviewed ? !chosen : !upload)">{{
          reviewed
            ? 'Version freigeben'
            : upload?.version
              ? 'Freigabe erneut versuchen'
              : 'Hochladen und freigeben'
        }}</Button>
      </form>
      <Button variant="outline" :disabled="busy" @click="refresh">Materialien aktualisieren</Button>
    </template>
  </div>
</template>
