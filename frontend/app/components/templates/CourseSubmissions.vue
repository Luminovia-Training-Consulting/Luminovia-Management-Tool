<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import {
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from 'reka-ui'
import {
  downloadCourseSubmission,
  readCourseSubmissions,
  setCourseSubmissionsEnabled,
  uploadCourseSubmissionFile,
  withdrawCourseSubmission,
  type CourseSubmissionEntry,
  type CourseSubmissionProjection,
} from '~/lib/course-submissions'
import { courseTime } from '~/lib/course-library'
import { fileSize } from '~/lib/files'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { acceptedFiles, learningSubmissionMaxBytes, uploadFailure } from '~/lib/document-upload'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import FilePicker from '~/components/ui/FilePicker.vue'

const props = defineProps<{
  ctx: WorkspaceContext
  room: CourseWorkspace
  zone?: string | null
  disabled?: boolean
}>()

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
  [() => props.room.id, () => props.ctx.session.access_token, currentCursor, reloadTick],
  () => {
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
  <Card id="course-submissions" class="grid min-w-0 gap-4 p-4 text-sm">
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

      <form
        v-if="room.writable && page.can_upload"
        class="grid min-w-0 gap-3 border-t pt-3"
        @submit.prevent="sendUpload"
      >
        <h4 class="font-semibold">Datei einreichen</h4>
        <p class="text-xs text-muted-foreground">Maximal 10 MiB. Erlaubte Formate: PDF, Bilder, TXT, Office.</p>
        <FilePicker
          label="Abgabedatei auswählen"
          :accept="acceptedFiles"
          :disabled="busy || disabled"
          @select="selectFile"
        />
        <p v-if="upload" class="wrap-anywhere text-xs text-muted-foreground">{{ upload.file.name }}</p>
        <Button type="submit" class="justify-self-start" :disabled="busy || disabled || !upload"
          >Abgabe hochladen</Button
        >
      </form>

      <ul v-if="page.entries.length" class="divide-y border-t">
        <li
          v-for="entry in page.entries"
          :key="entry.version_id"
          class="grid min-w-0 gap-2 py-3"
        >
          <strong class="wrap-anywhere">{{ entry.name }}</strong>
          <p class="wrap-anywhere text-xs text-muted-foreground">
            {{
              [entry.participant, fileSize(entry.size_bytes), courseTime(entry.submitted_at, effectiveZone)]
                .filter(Boolean)
                .join(' · ')
            }}
          </p>
          <div class="flex flex-wrap gap-2">
            <Button variant="outline" size="sm" :disabled="busy || disabled" @click="downloadEntry(entry)"
              >Herunterladen</Button
            >
            <Button
              v-if="room.writable && entry.can_withdraw"
              variant="ghost"
              size="sm"
              :disabled="busy || disabled"
              @click="confirmWithdraw = entry"
              >Zurückziehen</Button
            >
          </div>
        </li>
      </ul>
      <p v-else class="text-muted-foreground">Noch keine Abgaben vorhanden.</p>

      <div class="flex flex-wrap gap-2">
        <Button
          v-if="cursors.length"
          variant="outline"
          size="sm"
          :disabled="busy || loading"
          @click="cursors = cursors.slice(0, -1)"
          >Vorherige</Button
        >
        <Button
          v-if="page.next"
          variant="outline"
          size="sm"
          :disabled="busy || loading"
          @click="cursors = [...cursors, page.next]"
          >Nächste</Button
        >
      </div>
    </template>
  </Card>

  <DialogRoot
    :open="confirmWithdraw !== null"
    @update:open="
      (open) => {
        if (!open && !busy) confirmWithdraw = null
      }
    "
  >
    <DialogPortal>
      <DialogOverlay class="fixed inset-0 z-50 bg-foreground/30 backdrop-blur-xs" />
      <DialogContent
        class="fixed top-1/2 left-1/2 z-50 grid w-[min(26rem,calc(100%-2rem))] -translate-x-1/2 -translate-y-1/2 gap-4 rounded-xl border bg-card p-5 text-foreground shadow-xl focus:outline-none"
      >
        <DialogTitle class="text-base font-semibold">Abgabe zurückziehen</DialogTitle>
        <DialogDescription class="text-sm text-muted-foreground wrap-anywhere">
          Möchtest du die Datei „{{ confirmWithdraw?.name }}“ wirklich zurückziehen?
        </DialogDescription>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="busy" @click="confirmWithdraw = null">Abbrechen</Button>
          <Button variant="destructive" :disabled="busy" @click="confirmRemove"
            >Zurückziehen bestätigen</Button
          >
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
