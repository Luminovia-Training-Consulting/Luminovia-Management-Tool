<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { useInstallation } from '~/composables/useInstallation'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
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
import { abortSignalAny } from '~/lib/abort-signal'
import { invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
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
const emit = defineEmits<{ saved: []; partial: [] }>()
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
const ctx = { ...props.ctx, signal: abortSignalAny([ctrl.signal, props.ctx.signal]) }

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
  lookup = abortSignalAny([request.signal, ctx.signal])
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
    const signal = abortSignalAny([request.signal, ctx.signal])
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
    queue.value = [{ id: safeRandomUuid(), file: single, status: 'ready' }]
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
    additions.push({ id: safeRandomUuid(), file, status: 'ready' })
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
      if (succeeded > 0) {
        invalidateDomainQueries('files:discovery', 'course-job-files:')
      }
      if (failed > 0) {
        if (succeeded > 0) {
          emit('partial')
          error.value = `${succeeded} hochgeladen; ${failed} von ${pendingItems.length} Datei(en) konnten nicht hochgeladen werden.`
        } else {
          error.value = `${failed} von ${pendingItems.length} Datei(en) konnten nicht hochgeladen werden.`
        }
      } else if (succeeded > 0) {
        emit('saved')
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
const courseItems = computed<PortalSelectItem[]>(() => [
  selectItem(courseLoading.value ? 'Kurse werden geladen …' : 'Kurs auswählen', ''),
  ...filteredCourses.value.map((entry) =>
    selectItem(
      [
        courseTitle(entry),
        ...(entry.organisations?.name ? [entry.organisations.name] : []),
        ...(entry.course_sessions[0]
          ? [courseTime(entry.course_sessions[0].starts_at, entry.time_zone)]
          : []),
      ].join(' · '),
      entry.id,
    ),
  ),
])
const audienceItems = computed<PortalSelectItem[]>(() =>
  Object.entries(audienceLabels).map(([id, label]) => selectItem(label, id)),
)
const categoryItems: PortalSelectItem[] = [
  selectItem('Material', 'material'),
  selectItem('Bericht', 'report'),
]
const kindItems = computed<PortalSelectItem[]>(() => [
  ...(['material', 'cv', 'certificate', 'contract'] as const).map((id) => selectItem(kinds[id], id)),
  ...(props.teaching ? [selectItem('Rechnung', 'invoice')] : []),
])
const scopeItems: PortalSelectItem[] = (['job_before', 'job_after'] as const).map((id) =>
  selectItem(scopes[id], id),
)
const jobItems = computed<PortalSelectItem[]>(() => [
  selectItem(pending.value ? 'Wird geladen …' : 'Auftrag auswählen', ''),
  ...jobs.value.map((entry) =>
    selectItem(
      `${entry.title} · ${entry.customer_name} · ${entry.starts_at ? formatDateTimeDe(entry.starts_at) : entry.id.slice(-8)}`,
      entry.id,
    ),
  ),
])
function setAudience(value: unknown) {
  if (typeof value === 'string' && value in audienceLabels) audience.value = value as Audience
}
function setCategory(value: unknown) {
  if (value === 'material' || value === 'report') category.value = value
}
function setScope(value: unknown) {
  if (value === 'job_before' || value === 'job_after') scope.value = value
}
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm">
    <strong>{{ item ? 'Neue Version hochladen' : 'Datei strukturiert hochladen' }}</strong>
    <template v-if="!item">
      <div class="grid gap-1.5">
        <span class="text-xs font-medium text-muted">Upload-Ziel</span>
        <div
          class="inline-flex max-w-full flex-wrap gap-1 rounded-lg border border-hairline bg-surface-muted p-1"
        >
          <UButton
            type="button"
            size="sm"
            :color="uploadMode === 'personal' ? 'primary' : 'neutral'"
            :variant="uploadMode === 'personal' ? 'solid' : 'ghost'"
            icon="i-lucide-folder-open"
            :disabled="busy"
            @click="uploadMode = 'personal'"
          >
            Persönlich
          </UButton>
          <UButton
            type="button"
            size="sm"
            :color="uploadMode === 'course' ? 'primary' : 'neutral'"
            :variant="uploadMode === 'course' ? 'solid' : 'ghost'"
            icon="i-lucide-book-open"
            :disabled="busy"
            @click="uploadMode = 'course'"
          >
            Kursmaterial
          </UButton>
          <UButton
            v-if="canManageJobs"
            type="button"
            size="sm"
            :color="uploadMode === 'job' ? 'primary' : 'neutral'"
            :variant="uploadMode === 'job' ? 'solid' : 'ghost'"
            :disabled="busy"
            @click="uploadMode = 'job'"
          >
            Auftragsdokument
          </UButton>
        </div>
      </div>

      <template v-if="uploadMode === 'course'">
        <div class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/40 p-3">
          <span class="text-xs font-medium text-muted">1. Kurs auswählen</span>
          <SearchField
            v-model="courseSearch"
            label="Kurs suchen"
            placeholder="Kurs oder Firma suchen"
            maxlength="120"
            :disabled="busy"
          />
          <label class="grid min-w-0 gap-1">
            Kurs
            <USelect
              :model-value="toSelectValue(courseId)"
              :items="courseItems"
              value-key="value"
              label-key="label"
              :disabled="courseLoading || busy"
              class="w-full"
              @update:model-value="courseId = fromSelectValue($event)"
            />
          </label>
          <UAlert v-if="courseError" color="error" variant="soft" role="alert" :description="courseError" />
          <UButton
            v-if="courseError"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            @click="retry++"
          >
            Erneut versuchen
          </UButton>
        </div>

        <div class="grid gap-3 rounded-lg border border-hairline bg-surface-muted/40 p-3">
          <span class="text-xs font-medium text-muted">2. Sichtbarkeit &amp; Kategorie</span>
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="grid min-w-0 gap-1">
              Sichtbar für
              <USelect
                :model-value="audience"
                :items="audienceItems"
                value-key="value"
                label-key="label"
                :disabled="busy"
                class="w-full"
                @update:model-value="setAudience"
              />
            </label>
            <label v-if="capabilities?.lms" class="grid min-w-0 gap-1">
              Kategorie
              <USelect
                :model-value="category"
                :items="categoryItems"
                value-key="value"
                label-key="label"
                :disabled="busy"
                class="w-full"
                @update:model-value="setCategory"
              />
            </label>
          </div>
        </div>
      </template>

      <template v-else-if="uploadMode === 'personal'">
        <div class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3">
          <label class="grid min-w-0 gap-1"
            >Kategorie<USelect
              :model-value="kind"
              :items="kindItems"
              value-key="value"
              label-key="label"
              :disabled="busy"
              class="w-full"
              @update:model-value="kind = String($event ?? 'material')"
          /></label>
          <p class="text-xs text-muted">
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
            >Sichtbarkeit<USelect
              :model-value="scope"
              :items="scopeItems"
              value-key="value"
              label-key="label"
              :disabled="busy"
              class="w-full"
              @update:model-value="setScope"
          /></label>
          <SearchField
            v-model="search"
            label="Auftrag suchen"
            placeholder="Auftrag suchen"
            maxlength="120"
            :disabled="busy"
          />
          <label class="grid min-w-0 gap-1"
            >Auftrag<USelect
              :model-value="toSelectValue(job)"
              :items="jobItems"
              value-key="value"
              label-key="label"
              :disabled="pending || busy"
              class="w-full"
              @update:model-value="job = fromSelectValue($event)"
          /></label>
          <UButton v-if="error && !jobs.length" color="neutral" variant="outline" size="sm" @click="retry++">
            Erneut versuchen
          </UButton>
          <UButton
            v-else-if="cursor"
            color="neutral"
            variant="outline"
            size="sm"
            class="justify-self-start"
            :disabled="pending || busy"
            @click="loadJobs"
          >
            {{ pending ? 'Wird geladen …' : 'Weitere Aufträge laden' }}
          </UButton>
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
        <span class="text-xs font-medium text-muted">
          {{
            !item && uploadMode === 'course'
              ? '3. Dateien auswählen oder ablegen'
              : 'Dateien auswählen oder ablegen'
          }}
        </span>
        <UIcon name="i-lucide-upload" class="size-4 text-muted" aria-hidden="true" />
      </div>
      <PortalFilePicker
        label="Datei auswählen"
        :accept="pdf ? '.pdf' : acceptedFiles"
        :multiple="!item"
        :disabled="busy"
        @select="enqueue([$event])"
        @files="enqueue"
      />
      <p v-if="!item" class="text-xs text-muted">
        Ziehe eine oder mehrere Dateien hierher, um sie in die Upload-Warteschlange aufzunehmen.
      </p>
      <ul v-if="queue.length" class="grid gap-2">
        <li
          v-for="entry in queue"
          :key="entry.id"
          class="flex flex-wrap items-center justify-between gap-2 rounded-md border border-hairline bg-default px-3 py-2 text-xs"
        >
          <span class="flex min-w-0 flex-1 items-center gap-2 wrap-anywhere">
            <UIcon name="i-lucide-paperclip" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
            <span class="font-medium">{{ entry.file.name }}</span>
            <span class="text-muted tabular-nums">{{ formatSize(entry.file.size) }}</span>
          </span>
          <div class="flex shrink-0 items-center gap-1.5">
            <UBadge
              :color="entry.status === 'error' ? 'error' : entry.status === 'done' ? 'primary' : 'neutral'"
              variant="subtle"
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
            </UBadge>
            <UButton
              v-if="!busy && entry.status !== 'done'"
              type="button"
              size="sm"
              square
              color="neutral"
              variant="ghost"
              icon="i-lucide-x"
              class="size-11 lg:size-9 min-h-11 lg:min-h-9 justify-center rounded-full"
              :aria-label="`${entry.file.name} entfernen`"
              @click="removeFromQueue(entry.id)"
            />
          </div>
          <p v-if="entry.error" class="w-full text-danger">{{ entry.error }}</p>
        </li>
      </ul>
    </div>

    <UAlert v-if="error" color="error" variant="soft" role="alert" :description="error" />
    <UButton
      color="primary"
      variant="solid"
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
    </UButton>
  </section>
</template>
