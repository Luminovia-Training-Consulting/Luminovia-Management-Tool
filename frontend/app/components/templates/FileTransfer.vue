<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { BookOpen, FolderOpen, Paperclip, Upload, X } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import { useInstallation } from '~/composables/useInstallation'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import { coursePage, courseRequest, courseTime, courseTitle, type CourseSummary } from '~/lib/course-library'
import {
  audienceLabels,
  mayShare,
  readWorkspace,
  shareMaterial,
  uploadMaterial,
  type Audience,
  type WorkspaceContext,
} from '~/lib/course-workspace'
import { acceptedFiles, uploadDocument, uploadFailure, type UploadTarget } from '~/lib/document-upload'
import {
  attachmentJobs,
  currentFile,
  kinds,
  replacement,
  scopes,
  type FileJob,
  type JobCursor,
  type LibraryFile,
} from '~/lib/files'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { RequestContext } from '~/lib/scoped-rpc'

type UploadMode = 'course' | 'personal' | 'job'
type QueueStatus = 'ready' | 'uploading' | 'done' | 'error'

interface QueuedFile {
  id: string
  file: File
  status: QueueStatus
  error?: string
}

const props = defineProps<{ ctx: RequestContext; teaching: boolean; item?: LibraryFile }>()
const emit = defineEmits<{ saved: [] }>()
const config = useRuntimeConfig().public
const { capabilities } = useInstallation()

const canManageJobs = computed(() => props.ctx.permissions.includes('jobs.manage'))
const uploadMode = ref<UploadMode>('personal')
const kind = ref('material')
const scope = ref<'job_before' | 'job_after'>('job_before')
const search = ref('')
const jobs = shallowRef<FileJob[]>([])
const cursor = shallowRef<JobCursor | null>(null)
const job = ref('')
const courses = shallowRef<CourseSummary[]>([])
const courseSearch = ref('')
const courseId = ref('')
const courseLoading = ref(false)
const courseError = ref('')
const audience = ref<Audience>('staff')
const category = ref<'material' | 'report'>('material')
const queue = shallowRef<QueuedFile[]>([])
const dragging = ref(false)
const error = ref('')
const busy = ref(false)
const pending = ref(false)
const retry = ref(0)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }

const filteredCourses = computed(() => {
  const term = courseSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return courses.value
  return courses.value.filter((entry) =>
    [courseTitle(entry), entry.organisations?.name ?? ''].join(' ').toLocaleLowerCase('de').includes(term),
  )
})

const selectedCourse = computed(() => courses.value.find((entry) => entry.id === courseId.value))

const target = computed<UploadTarget | undefined>(() => {
  if (props.item) return replacement(ctx, props.item, props.teaching)
  if (uploadMode.value === 'course') return undefined
  if (uploadMode.value === 'job') {
    if (!canManageJobs.value || !jobs.value.some((entry) => entry.id === job.value)) return undefined
    return { scope: scope.value, kind: 'material', jobId: job.value }
  }
  const value = kind.value
  if (
    value === 'material' ||
    value === 'cv' ||
    value === 'certificate' ||
    value === 'contract' ||
    (value === 'invoice' && props.teaching)
  )
    return { scope: 'personal', kind: value }
  return undefined
})

const pdf = computed(() => target.value?.kind === 'contract' || target.value?.kind === 'invoice')
const readyItems = computed(() =>
  queue.value.filter((entry) => entry.status === 'ready' || entry.status === 'error'),
)
const canSubmitCourse = computed(
  () =>
    uploadMode.value === 'course' && !props.item && Boolean(selectedCourse.value && readyItems.value.length),
)

function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

watch([uploadMode, scope, job, courseId], () => {
  queue.value = []
  error.value = ''
})
watch(kind, () => {
  error.value = ''
})

let lookup: AbortSignal
watch([uploadMode, scope, search, retry], (_, __, cleanup) => {
  jobs.value = []
  cursor.value = null
  job.value = ''
  if (uploadMode.value !== 'job') return
  const request = new AbortController()
  lookup = AbortSignal.any([request.signal, ctx.signal])
  pending.value = true
  const timer = setTimeout(() => void loadJobs(), 240)
  cleanup(() => {
    clearTimeout(timer)
    request.abort()
    pending.value = false
  })
})

watch(
  [uploadMode, retry],
  (_, __, cleanup) => {
    if (props.item || uploadMode.value !== 'course' || courses.value.length) return
    const request = new AbortController()
    const signal = AbortSignal.any([request.signal, ctx.signal])
    courseLoading.value = true
    courseError.value = ''
    cleanup(() => request.abort())
    void (async () => {
      try {
        const { data, error: rpcError } = await ctx.client
          .rpc('course_library', courseRequest(ctx.session.user.id))
          .abortSignal(signal)
        if (signal.aborted) return
        if (rpcError) throw rpcError
        courses.value = coursePage(data)
      } catch {
        if (!signal.aborted) courseError.value = 'Kurse konnten nicht geladen werden.'
      } finally {
        if (!signal.aborted) courseLoading.value = false
      }
    })()
  },
  { immediate: true },
)

async function loadJobs() {
  const signal = lookup
  error.value = ''
  pending.value = true
  try {
    const result = await attachmentJobs({ ...ctx, signal }, search.value, cursor.value)
    if (signal.aborted) return
    jobs.value = [...jobs.value, ...result.items]
    cursor.value = result.next_cursor
  } catch {
    if (!signal.aborted) error.value = 'Aufträge konnten nicht geladen werden.'
  } finally {
    if (!signal.aborted) pending.value = false
  }
}

function enqueue(files: File[]) {
  if (!files.length) return
  error.value = ''
  if (props.item) {
    const single = files[0]
    if (!single) return
    queue.value = [{ id: crypto.randomUUID(), file: single, status: 'ready' }]
    return
  }
  const existing = new Set(
    queue.value.map((entry) => `${entry.file.name}:${entry.file.size}:${entry.file.lastModified}`),
  )
  const additions: QueuedFile[] = []
  for (const file of files) {
    const signature = `${file.name}:${file.size}:${file.lastModified}`
    if (existing.has(signature)) continue
    existing.add(signature)
    additions.push({ id: crypto.randomUUID(), file, status: 'ready' })
  }
  if (additions.length) queue.value = [...queue.value, ...additions]
}

function removeFromQueue(id: string) {
  if (busy.value) return
  queue.value = queue.value.filter((entry) => entry.id !== id)
}

function onDragOver(event: DragEvent) {
  if (busy.value) return
  event.preventDefault()
  dragging.value = true
}

function onDragLeave() {
  dragging.value = false
}

function onDrop(event: DragEvent) {
  event.preventDefault()
  dragging.value = false
  if (busy.value) return
  const dropped = Array.from(event.dataTransfer?.files ?? [])
  enqueue(dropped)
}

function updateItem(id: string, patch: Partial<QueuedFile>) {
  queue.value = queue.value.map((entry) => (entry.id === id ? { ...entry, ...patch } : entry))
}

async function submit() {
  const pendingItems = readyItems.value
  if (busy.value || !pendingItems.length) return
  error.value = ''
  busy.value = true
  let succeeded = 0
  let failed = 0
  try {
    if (!props.item && uploadMode.value === 'course') {
      const course = selectedCourse.value
      if (!course) return
      const wsCtx: WorkspaceContext = {
        ...ctx,
        run: course.id,
        installation: capabilities.value ?? undefined,
        config,
      }
      const workspace = await readWorkspace(wsCtx)
      if (!workspace || !mayShare(workspace)) {
        error.value = 'Für diesen Kurs liegt keine Upload-Freigabe vor.'
        return
      }
      const finalCategory = workspace.lms ? category.value : 'material'
      for (const entry of pendingItems) {
        if (ctx.signal.aborted) break
        updateItem(entry.id, { status: 'uploading', error: undefined })
        try {
          const version = await uploadMaterial(wsCtx, workspace, entry.file, entry.id)
          ctx.signal.throwIfAborted()
          await shareMaterial(wsCtx, workspace, version, audience.value, finalCategory)
          updateItem(entry.id, { status: 'done' })
          succeeded++
        } catch (cause) {
          if (ctx.signal.aborted) break
          failed++
          updateItem(entry.id, { status: 'error', error: uploadFailure(cause) })
        }
      }
    } else {
      const dest = target.value
      if (!dest) return
      if (props.item) await currentFile(ctx, props.item)
      if ('jobId' in dest) await attachmentJobs(ctx, '', null, dest.jobId)
      for (const entry of pendingItems) {
        if (ctx.signal.aborted) break
        updateItem(entry.id, { status: 'uploading', error: undefined })
        try {
          await uploadDocument(ctx.client, ctx.session, config, dest, entry.file, entry.id, ctx.signal)
          updateItem(entry.id, { status: 'done' })
          succeeded++
        } catch (cause) {
          if (ctx.signal.aborted) break
          failed++
          const msg =
            cause instanceof Error && cause.message === 'changed'
              ? 'Die Auswahl hat sich geändert. Bitte neu laden.'
              : uploadFailure(cause)
          updateItem(entry.id, { status: 'error', error: msg })
        }
      }
    }
    if (!ctx.signal.aborted) {
      if (succeeded > 0) emit('saved')
      if (failed > 0) {
        error.value = `${failed} von ${pendingItems.length} Datei(en) konnten nicht hochgeladen werden.`
      }
    }
  } catch (cause) {
    if (!ctx.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'changed'
          ? 'Die Auswahl hat sich geändert. Bitte neu laden.'
          : uploadFailure(cause)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm">
    <strong>{{ item ? 'Neue Version hochladen' : 'Datei strukturiert hochladen' }}</strong>
    <template v-if="!item">
      <div class="grid gap-1.5">
        <span class="text-xs font-medium text-muted-foreground">Upload-Ziel</span>
        <div
          class="inline-flex max-w-full flex-wrap gap-1 rounded-lg border border-hairline bg-surface-muted p-1"
        >
          <Button
            type="button"
            size="sm"
            :variant="uploadMode === 'personal' ? 'default' : 'ghost'"
            :disabled="busy"
            @click="uploadMode = 'personal'"
          >
            <FolderOpen class="size-4" aria-hidden="true" />
            Persönlich
          </Button>
          <Button
            type="button"
            size="sm"
            :variant="uploadMode === 'course' ? 'default' : 'ghost'"
            :disabled="busy"
            @click="uploadMode = 'course'"
          >
            <BookOpen class="size-4" aria-hidden="true" />
            Kursmaterial
          </Button>
          <Button
            v-if="canManageJobs"
            type="button"
            size="sm"
            :variant="uploadMode === 'job' ? 'default' : 'ghost'"
            :disabled="busy"
            @click="uploadMode = 'job'"
          >
            Auftragsdokument
          </Button>
        </div>
      </div>

      <template v-if="uploadMode === 'course'">
        <div class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/40 p-3">
          <span class="text-xs font-medium text-muted-foreground">1. Kurs auswählen</span>
          <SearchField
            v-model="courseSearch"
            label="Kurs suchen"
            placeholder="Kurs oder Firma suchen"
            maxlength="120"
            :disabled="busy"
          />
          <label class="grid min-w-0 gap-1">
            Kurs
            <Select v-model="courseId" :disabled="courseLoading || busy">
              <option value="">{{ courseLoading ? 'Kurse werden geladen …' : 'Kurs auswählen' }}</option>
              <option v-for="entry in filteredCourses" :key="entry.id" :value="entry.id">
                {{ courseTitle(entry) }}
                <template v-if="entry.organisations?.name"> · {{ entry.organisations.name }}</template>
                <template v-if="entry.course_sessions[0]">
                  · {{ courseTime(entry.course_sessions[0].starts_at, entry.time_zone) }}
                </template>
              </option>
            </Select>
          </label>
          <Alert v-if="courseError" tone="destructive">{{ courseError }}</Alert>
          <Button v-if="courseError" type="button" variant="outline" size="sm" @click="retry++">
            Erneut versuchen
          </Button>
        </div>

        <div class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/40 p-3">
          <span class="text-xs font-medium text-muted-foreground">2. Sichtbarkeit &amp; Kategorie</span>
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="grid min-w-0 gap-1">
              Sichtbar für
              <Select v-model="audience" :disabled="busy">
                <option v-for="(label, id) in audienceLabels" :key="id" :value="id">{{ label }}</option>
              </Select>
            </label>
            <label v-if="capabilities?.lms" class="grid min-w-0 gap-1">
              Kategorie
              <Select v-model="category" :disabled="busy">
                <option value="material">Material</option>
                <option value="report">Bericht</option>
              </Select>
            </label>
          </div>
        </div>
      </template>

      <template v-else-if="uploadMode === 'personal'">
        <div class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3">
          <label class="grid min-w-0 gap-1"
            >Kategorie<Select v-model="kind" :disabled="busy"
              ><option
                v-for="id in ['material', 'cv', 'certificate', 'contract'] as const"
                :key="id"
                :value="id"
              >
                {{ kinds[id] }}
              </option>
              <option v-if="teaching" value="invoice">Rechnung</option></Select
            ></label
          >
          <p class="text-xs text-muted-foreground">
            {{
              pdf
                ? 'Für Verträge und Rechnungen sind ausschließlich PDF-Dateien zulässig.'
                : 'Erlaubte Dateiformate werden nach dem Upload automatisch auf Sicherheit geprüft.'
            }}
          </p>
        </div>
      </template>

      <template v-else>
        <div class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/40 p-3">
          <label class="grid min-w-0 gap-1"
            >Sichtbarkeit<Select v-model="scope" :disabled="busy"
              ><option v-for="id in ['job_before', 'job_after'] as const" :key="id" :value="id">
                {{ scopes[id] }}
              </option></Select
            ></label
          >
          <SearchField
            v-model="search"
            label="Auftrag suchen"
            placeholder="Auftrag suchen"
            maxlength="120"
            :disabled="busy"
          />
          <label class="grid min-w-0 gap-1"
            >Auftrag<Select v-model="job" :disabled="pending || busy"
              ><option value="">{{ pending ? 'Wird geladen …' : 'Auftrag auswählen' }}</option>
              <option v-for="entry in jobs" :key="entry.id" :value="entry.id">
                {{ entry.title }} · {{ entry.customer_name }} ·
                {{ entry.starts_at ? formatDateTimeDe(entry.starts_at) : entry.id.slice(-8) }}
              </option></Select
            ></label
          >
          <Button v-if="error && !jobs.length" variant="outline" size="sm" @click="retry++">
            Erneut versuchen
          </Button>
          <Button
            v-else-if="cursor"
            variant="outline"
            size="sm"
            class="justify-self-start"
            :disabled="pending || busy"
            @click="loadJobs"
          >
            {{ pending ? 'Wird geladen …' : 'Weitere Aufträge laden' }}
          </Button>
        </div>
      </template>
    </template>

    <div
      v-if="item || uploadMode !== 'course' || selectedCourse"
      class="grid gap-2 rounded-lg border border-dashed p-3 transition-colors"
      :class="dragging ? 'border-primary bg-accent/40' : 'border-hairline bg-surface-muted/40'"
      @dragover="onDragOver"
      @dragleave="onDragLeave"
      @drop="onDrop"
    >
      <div class="flex items-center justify-between gap-2">
        <span class="text-xs font-medium text-muted-foreground">
          {{
            !item && uploadMode === 'course'
              ? '3. Dateien auswählen oder ablegen'
              : 'Dateien auswählen oder ablegen'
          }}
        </span>
        <Upload class="size-4 text-muted-foreground" aria-hidden="true" />
      </div>
      <FilePicker
        label="Datei auswählen"
        :accept="pdf ? '.pdf' : acceptedFiles"
        :multiple="!item"
        :disabled="busy"
        @select="enqueue([$event])"
        @files="enqueue"
      />
      <p v-if="!item" class="text-xs text-muted-foreground">
        Ziehe eine oder mehrere Dateien hierher, um sie in die Upload-Warteschlange aufzunehmen.
      </p>
      <ul v-if="queue.length" class="grid gap-2">
        <li
          v-for="entry in queue"
          :key="entry.id"
          class="flex flex-wrap items-center justify-between gap-2 rounded-md border border-hairline bg-card px-3 py-2 text-xs"
        >
          <span class="flex min-w-0 flex-1 items-center gap-2 wrap-anywhere">
            <Paperclip class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
            <span class="font-medium">{{ entry.file.name }}</span>
            <span class="text-muted-foreground tabular-nums">{{ formatSize(entry.file.size) }}</span>
          </span>
          <div class="flex shrink-0 items-center gap-1.5">
            <Badge
              :variant="
                entry.status === 'error' ? 'destructive' : entry.status === 'done' ? 'default' : 'secondary'
              "
            >
              {{
                entry.status === 'uploading'
                  ? 'Wird geprüft …'
                  : entry.status === 'done'
                    ? 'Gespeichert'
                    : entry.status === 'error'
                      ? 'Fehler'
                      : 'Bereit'
              }}
            </Badge>
            <Button
              v-if="!busy && entry.status !== 'done'"
              type="button"
              size="icon-sm"
              variant="ghost"
              shape="pill"
              :aria-label="`${entry.file.name} entfernen`"
              @click="removeFromQueue(entry.id)"
            >
              <X class="size-3.5" aria-hidden="true" />
            </Button>
          </div>
          <p v-if="entry.error" class="w-full text-danger">{{ entry.error }}</p>
        </li>
      </ul>
    </div>

    <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    <Button
      :disabled="!readyItems.length || busy || (!target && !canSubmitCourse)"
      class="justify-self-start"
      @click="submit"
    >
      {{
        busy
          ? 'Wird geprüft …'
          : item
            ? 'Neue Version speichern'
            : uploadMode === 'course'
              ? readyItems.length > 1
                ? `${readyItems.length} Dateien hochladen und zuordnen`
                : 'Hochladen und dem Kurs zuordnen'
              : readyItems.length > 1
                ? `${readyItems.length} Dateien hochladen`
                : 'Hochladen'
      }}
    </Button>
  </section>
</template>
