<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import {
  downloadCourseSubmission,
  readCourseSubmissions,
  setCourseSubmissionsEnabled,
  uploadCourseSubmissionFile,
  withdrawCourseSubmission,
  type CourseSubmissionEntry,
  type CourseSubmissionProjection,
} from '~/lib/course-submissions'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { learningSubmissionMaxBytes, uploadFailure } from '~/lib/document-upload'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import CourseSubmissionForm from '~/components/molecules/CourseSubmissionForm.vue'
import CourseSubmissionList from '~/components/organisms/CourseSubmissionList.vue'
import CourseSubmissionWithdrawDialog from '~/components/molecules/CourseSubmissionWithdrawDialog.vue'

const props = withDefaults(
  defineProps<{
    ctx: WorkspaceContext
    room: CourseWorkspace
    zone?: string | null
    disabled?: boolean
    eager?: boolean
  }>(),
  { eager: true },
)

const opened = ref(props.eager)
watch(
  () => props.eager,
  (next) => {
    if (next) opened.value = true
  },
)

const cursors = ref<string[]>([])
const reloadTick = ref(0)
const page = shallowRef<CourseSubmissionProjection>()
const loading = ref(false)
const busy = ref(false)
const loadError = ref('')
const actionError = ref('')
const notice = ref('')
const upload = shallowRef<{ file: File; key: string }>()
const confirmWithdraw = shallowRef<CourseSubmissionEntry | null>(null)

const currentCursor = computed(() => cursors.value.at(-1) ?? null)
const effectiveZone = computed(() => props.zone || props.room.zone || 'Europe/Berlin')

let activeLoad: AbortController | undefined
const actionController = new AbortController()
onScopeDispose(() => {
  activeLoad?.abort()
  actionController.abort()
})

function scopedContext(signal: AbortSignal): WorkspaceContext {
  return {
    ...props.ctx,
    signal: AbortSignal.any([props.ctx.signal, signal]),
  }
}

watch(
  [opened, () => props.room.id, () => props.ctx.session.access_token, currentCursor, reloadTick],
  ([isOpen]) => {
    if (!isOpen) return
    activeLoad?.abort()
    const controller = new AbortController()
    activeLoad = controller
    loading.value = true
    loadError.value = ''
    void readCourseSubmissions(scopedContext(controller.signal), props.room, currentCursor.value)
      .then((data) => {
        if (!controller.signal.aborted) page.value = data
      })
      .catch((err) => {
        if (controller.signal.aborted) return
        loadError.value =
          err instanceof Error && err.message === 'denied'
            ? 'Kein Zugriff auf die Kursabgaben.'
            : 'Kursabgaben konnten nicht geladen werden.'
      })
      .finally(() => {
        if (!controller.signal.aborted) loading.value = false
      })
  },
  { immediate: true },
)

function refresh() {
  actionError.value = ''
  reloadTick.value++
}

async function toggleEnabled() {
  const current = page.value
  if (!current || !current.can_manage || !props.room.writable || busy.value || props.disabled) return
  busy.value = true
  actionError.value = ''
  notice.value = ''
  try {
    const enabled = await setCourseSubmissionsEnabled(
      scopedContext(actionController.signal),
      props.room,
      !current.enabled,
    )
    if (actionController.signal.aborted) return
    notice.value = enabled ? 'Abgaben aktiviert.' : 'Abgaben deaktiviert.'
    reloadTick.value++
  } catch {
    if (!actionController.signal.aborted)
      actionError.value = 'Die Einstellung konnte nicht gespeichert werden.'
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}

function selectFile(file: File) {
  if (busy.value || props.disabled) return
  actionError.value = ''
  notice.value = ''
  upload.value = { file, key: crypto.randomUUID() }
}

async function sendUpload() {
  const pending = upload.value
  if (!pending || !page.value?.can_upload || !props.room.writable || busy.value || props.disabled) return
  busy.value = true
  actionError.value = ''
  notice.value = ''
  try {
    await uploadCourseSubmissionFile(
      scopedContext(actionController.signal),
      props.room,
      pending.file,
      pending.key,
    )
    if (actionController.signal.aborted) return
    upload.value = undefined
    notice.value = 'Abgabe hochgeladen.'
    cursors.value = []
    reloadTick.value++
  } catch (err) {
    if (!actionController.signal.aborted)
      actionError.value = uploadFailure(err, learningSubmissionMaxBytes / (1024 * 1024))
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}

async function downloadEntry(entry: CourseSubmissionEntry) {
  if (busy.value || props.disabled) return
  busy.value = true
  actionError.value = ''
  try {
    await downloadCourseSubmission(scopedContext(actionController.signal), props.room, entry)
  } catch {
    if (!actionController.signal.aborted)
      actionError.value = 'Die Datei konnte nicht heruntergeladen werden.'
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}

async function confirmRemove() {
  const entry = confirmWithdraw.value
  if (!entry || !props.room.writable || busy.value || props.disabled) return
  busy.value = true
  actionError.value = ''
  notice.value = ''
  try {
    await withdrawCourseSubmission(scopedContext(actionController.signal), props.room, entry.version_id)
    if (actionController.signal.aborted) return
    confirmWithdraw.value = null
    notice.value = 'Abgabe zurückgezogen.'
    reloadTick.value++
  } catch {
    if (!actionController.signal.aborted)
      actionError.value = 'Die Abgabe konnte nicht zurückgezogen werden.'
  } finally {
    if (!actionController.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <Card
    v-if="!opened"
    id="course-submissions"
    class="flex flex-wrap items-center justify-between gap-3 p-4 text-sm"
  >
    <h3 class="text-base font-semibold">Kursabgaben</h3>
    <Button variant="outline" @click="opened = true">Abgaben öffnen</Button>
  </Card>
  <Card v-else id="course-submissions" class="grid min-w-0 gap-4 p-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="text-base font-semibold">Kursabgaben</h3>
      <Button variant="outline" size="sm" :disabled="loading || busy" @click="refresh"
        >Abgaben aktualisieren</Button
      >
    </div>

    <p v-if="notice" role="status" class="text-success">{{ notice }}</p>
    <p v-if="actionError" role="alert" class="text-danger">{{ actionError }}</p>
    <p v-if="loading" role="status" class="text-muted-foreground">Abgaben werden geladen …</p>
    <div v-if="loadError" role="alert" class="grid gap-2">
      <p class="text-danger">{{ loadError }}</p>
      <Button variant="outline" size="sm" class="justify-self-start" @click="refresh"
        >Erneut versuchen</Button
      >
    </div>

    <template v-if="page">
      <p class="text-muted-foreground">
        {{
          !room.writable
            ? 'Kursabgaben sind derzeit schreibgeschützt.'
            : page.enabled
              ? 'Die Dateiabgabe ist für diesen Kurs geöffnet.'
              : 'Die Dateiabgabe ist derzeit geschlossen.'
        }}
      </p>

      <Button
        v-if="room.writable && page.can_manage"
        variant="secondary"
        class="justify-self-start"
        :disabled="busy || disabled"
        @click="toggleEnabled"
        >{{ page.enabled ? 'Abgaben deaktivieren' : 'Abgaben aktivieren' }}</Button
      >

      <CourseSubmissionForm
        v-if="room.writable && page.can_upload"
        :upload="upload"
        :disabled="busy || disabled"
        @select="selectFile"
        @submit="sendUpload"
      />

      <CourseSubmissionList
        :entries="page.entries"
        :zone="effectiveZone"
        :writable="room.writable"
        :disabled="busy || disabled"
        :pagination-disabled="busy || loading"
        :has-previous="cursors.length > 0"
        :has-next="Boolean(page.next)"
        @download="downloadEntry"
        @withdraw="confirmWithdraw = $event"
        @previous="cursors = cursors.slice(0, -1)"
        @next="page.next && (cursors = [...cursors, page.next])"
      />
    </template>
  </Card>

  <CourseSubmissionWithdrawDialog
    :entry="confirmWithdraw"
    :busy="busy"
    @close="confirmWithdraw = null"
    @confirm="confirmRemove"
  />
</template>
