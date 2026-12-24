<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileFiltersBar, {
  type FileBatchKind,
  type FileSortOrder,
} from '~/components/organisms/FileFiltersBar.vue'
import FileList from '~/components/organisms/FileList.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { deletionAccess } from '~/lib/entity-removal'
import { fileArchive } from '~/lib/file-batch'
import {
  canArchiveFile,
  canManageLecturerFile,
  discoverFiles,
  fileSize,
  kinds,
  renameFile,
  saveLabels,
  scopes,
  statuses,
  type LibraryFile,
} from '~/lib/files'
import type { DocumentCursor } from '~/lib/profile'
import type { RequestContext } from '~/lib/scoped-rpc'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const props = defineProps<{
  ctx: RequestContext
  selectedId?: string
  revision: number
  initialSearch: string
  searchRevision?: number
}>()

const issue = defineModel<string>('issue', { required: true })
const message = defineModel<string>('message', { required: true })
const loading = defineModel<boolean>('loading', { required: true })

const emit = defineEmits<{
  inspect: [item: LibraryFile]
  removed: [ids: string[], archived: boolean]
  updated: [
    patches: Array<{
      id: string
      personal_folder: string
      personal_tags: string[]
      personal_version: number
    }>,
  ]
}>()

const config = useRuntimeConfig().public
const filters = ref({
  search: props.initialSearch,
  kind: '',
  folder: '',
  tag: '',
  mine: false,
})
const scopeFilter = ref('')
const statusFilter = ref('')
const sort = ref<FileSortOrder>('date_desc')
const rows = shallowRef<LibraryFile[]>([])
const more = shallowRef<DocumentCursor>()
const error = ref<'denied' | 'unavailable'>()
const selection = shallowRef<ReadonlySet<string>>(new Set())
const selecting = ref(false)
const count = ref(0)
const batchKind = ref<FileBatchKind>()
const batchTotal = ref(0)
const batch = shallowRef<AbortController>()
const canDeleteDocs = ref(false)
let deleteAccessCheckedFor: RequestContext | undefined
let lastToggledId: string | undefined
const localRevision = ref(0)
const archiveDialogOpen = ref(false)
const archiveTargets = shallowRef<LibraryFile[]>([])
const archiveWasBulk = ref(false)
const labelDialogOpen = ref(false)
const applyFolder = ref(false)
const applyTags = ref(false)
const tagMode = ref<'replace' | 'merge'>('replace')
const bulkFolder = ref('')
const bulkTags = ref('')
const deleteQueue = shallowRef<LibraryFile[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
const dropDragging = ref(false)
const dropQueue = shallowRef<File[]>([])
const dropDialogOpen = ref(false)
let advancingDelete = false
let request: AbortController | undefined

const folderSuggestions = computed(() => {
  const unique = new Set<string>()
  for (const item of rows.value) {
    if (item.personal_folder?.trim()) unique.add(item.personal_folder.trim())
    if (unique.size >= 8) break
  }
  return [...unique]
})
const tagSuggestions = computed(() => {
  const unique = new Set<string>()
  for (const item of rows.value) {
    for (const tag of item.personal_tags ?? []) {
      if (tag.trim()) unique.add(tag.trim())
      if (unique.size >= 10) break
    }
    if (unique.size >= 10) break
  }
  return [...unique]
})

const sortedRows = computed(() => {
  const list = rows.value.filter((item) => {
    if (scopeFilter.value && item.scope !== scopeFilter.value) return false
    if (statusFilter.value && item.status !== statusFilter.value) return false
    return true
  })
  switch (sort.value) {
    case 'date_asc':
      return list.sort((a, b) => a.created_at.localeCompare(b.created_at))
    case 'name_asc':
      return list.sort((a, b) =>
        a.original_name.localeCompare(b.original_name, 'de', { sensitivity: 'base' }),
      )
    case 'name_desc':
      return list.sort((a, b) =>
        b.original_name.localeCompare(a.original_name, 'de', { sensitivity: 'base' }),
      )
    case 'size_desc':
      return list.sort((a, b) => b.size_bytes - a.size_bytes)
    case 'size_asc':
      return list.sort((a, b) => a.size_bytes - b.size_bytes)
    default:
      return list.sort((a, b) => b.created_at.localeCompare(a.created_at))
  }
})

const selectedRows = computed(() => sortedRows.value.filter((item) => selection.value.has(item.id)))
const selectedSizeLabel = computed(() => {
  const bytes = selectedRows.value.reduce((total, item) => total + item.size_bytes, 0)
  return bytes > 0 ? fileSize(bytes) : ''
})
const zipEligibleRows = computed(() =>
  selectedRows.value.filter((item) => item.status === 'clean' && !!item.current_version_id),
)
const softDeletableIds = computed(() => {
  const ids = new Set<string>()
  for (const item of rows.value) {
    if (canArchiveFile(props.ctx, item) || canManageLecturerFile(props.ctx, item)) ids.add(item.id)
  }
  return ids
})
const archivableRows = computed(() =>
  selectedRows.value.filter((item) => softDeletableIds.value.has(item.id)),
)
const labelableRows = computed(() => selectedRows.value.filter((item) => item.personal_version !== undefined))
const activeDeleteTarget = computed(() => deleteQueue.value[0])
const archiveSkippedCount = computed(() => {
  if (!archiveWasBulk.value || !archiveTargets.value.length) return 0
  return Math.max(0, selectedRows.value.length - archiveTargets.value.length)
})

function ensureDeleteAccess() {
  const active = props.ctx
  if (deleteAccessCheckedFor === active) return
  deleteAccessCheckedFor = active
  void deletionAccess(active)
    .then((access) => {
      if (!active.signal.aborted && props.ctx === active)
        canDeleteDocs.value = access.kinds.includes('document')
    })
    .catch(() => {})
}
function resetFilters() {
  filters.value = { search: '', kind: '', folder: '', tag: '', mine: false }
  scopeFilter.value = ''
  statusFilter.value = ''
  sort.value = 'date_desc'
}
function startSelect() {
  selecting.value = true
  ensureDeleteAccess()
}
function toggle(item: LibraryFile, shiftKey = false) {
  if (batch.value) return
  if (!selecting.value) startSelect()
  const next = new Set(selection.value)
  const shouldSelect = !next.has(item.id)
  if (shiftKey && lastToggledId) {
    const startIdx = sortedRows.value.findIndex((row) => row.id === lastToggledId)
    const endIdx = sortedRows.value.findIndex((row) => row.id === item.id)
    if (startIdx >= 0 && endIdx >= 0) {
      const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
      for (let idx = from; idx <= to; idx++) {
        const entry = sortedRows.value[idx]
        if (!entry) continue
        if (shouldSelect) next.add(entry.id)
        else next.delete(entry.id)
      }
      selection.value = next
      lastToggledId = item.id
      return
    }
  }
  if (shouldSelect) next.add(item.id)
  else next.delete(item.id)
  selection.value = next
  lastToggledId = item.id
}
function toggleAll(checked: boolean) {
  if (batch.value) return
  if (checked) {
    startSelect()
    selectAll()
  } else {
    resetSelection()
  }
}
function selectAll() {
  selection.value = new Set(sortedRows.value.map((row) => row.id))
  lastToggledId = sortedRows.value.at(-1)?.id
}
function resetSelection() {
  selection.value = new Set()
  lastToggledId = undefined
}
function clearSelection() {
  batch.value?.abort()
  batch.value = undefined
  batchKind.value = undefined
  batchTotal.value = 0
  selecting.value = false
  archiveDialogOpen.value = false
  archiveTargets.value = []
  labelDialogOpen.value = false
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  advancingDelete = false
  lastToggledId = undefined
  selection.value = new Set()
}
function exportCsv() {
  const targets = selecting.value && selection.value.size ? selectedRows.value : sortedRows.value
  if (!targets.length) return
  downloadCsv(
    'dateien-metadaten.csv',
    [
      'ID',
      'Dateiname',
      'Kategorie',
      'Bereich',
      'Status',
      'MIME-Typ',
      'Größe (Bytes)',
      'Ordner',
      'Tags',
      'Erstellt am',
    ],
    targets.map((item) => [
      item.id,
      item.original_name,
      kinds[item.kind as keyof typeof kinds] ?? item.kind,
      scopes[item.scope],
      statuses[item.status] ?? item.status,
      item.mime_type,
      item.size_bytes,
      item.personal_folder ?? '',
      item.personal_tags?.join(', ') ?? '',
      item.created_at,
    ]),
  )
}
function exportJson() {
  const targets = selecting.value && selection.value.size ? selectedRows.value : sortedRows.value
  if (!targets.length) return
  saveBlob(
    new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
    'dateien-metadaten.json',
  )
}
async function zip() {
  if (batch.value || !zipEligibleRows.value.length) return
  const controller = new AbortController()
  batch.value = controller
  batchKind.value = 'zip'
  batchTotal.value = zipEligibleRows.value.length
  issue.value = message.value = ''
  count.value = 0
  const signal = AbortSignal.any([props.ctx.signal, controller.signal])
  try {
    const data = await fileArchive({ ...props.ctx, signal }, config, zipEligibleRows.value, (value) => {
      if (!signal.aborted) count.value = value
    })
    if (!signal.aborted) saveBlob(data, 'Dateien.zip')
  } catch {
    if (!signal.aborted)
      issue.value = 'Archiv nicht erstellt. Bitte prüfe die Dateiauswahl und die Zugriffsrechte.'
  } finally {
    if (batch.value === controller) {
      batch.value = undefined
      batchKind.value = undefined
      batchTotal.value = 0
    }
  }
}
async function runArchive(targets: LibraryFile[]) {
  if (batch.value || !targets.length) return
  const skipped = archiveSkippedCount.value
  const controller = new AbortController()
  batch.value = controller
  batchKind.value = 'archive'
  batchTotal.value = targets.length
  archiveDialogOpen.value = false
  archiveTargets.value = []
  issue.value = message.value = ''
  count.value = 0
  const signal = AbortSignal.any([props.ctx.signal, controller.signal])
  let done = 0
  let failed = 0
  const removedIds = new Set<string>()
  try {
    for (const item of targets) {
      if (signal.aborted) break
      try {
        await renameFile({ ...props.ctx, signal }, item, item.original_name, true, {
          managed: canManageLecturerFile(props.ctx, item),
        })
        removedIds.add(item.id)
        done++
      } catch {
        failed++
      }
      if (!signal.aborted) count.value = done + failed
    }
    if (!signal.aborted) {
      rows.value = rows.value.filter((item) => !removedIds.has(item.id))
      const remaining = new Set(selection.value)
      for (const id of removedIds) remaining.delete(id)
      selection.value = remaining
      if (removedIds.size) emit('removed', [...removedIds], true)
      if (done) {
        const suffix = skipped ? ` (${skipped} übersprungen)` : ''
        message.value = `${done} Datei(en) archiviert${suffix}.`
        if (!failed && !remaining.size) clearSelection()
      }
      if (failed) {
        issue.value = `${failed} Datei(en) konnten nicht archiviert werden.`
      }
    }
  } finally {
    if (batch.value === controller) {
      batch.value = undefined
      batchKind.value = undefined
      batchTotal.value = 0
    }
  }
}
function openBulkArchive() {
  if (!archivableRows.value.length || batch.value) return
  archiveWasBulk.value = true
  archiveTargets.value = [...archivableRows.value]
  archiveDialogOpen.value = true
}
function openSingleArchive(item: LibraryFile) {
  if (!softDeletableIds.value.has(item.id) || batch.value) return
  archiveWasBulk.value = false
  archiveTargets.value = [item]
  archiveDialogOpen.value = true
}
function confirmArchive() {
  return runArchive([...archiveTargets.value])
}
function openLabelDialog() {
  if (!labelableRows.value.length || batch.value) return
  bulkFolder.value = ''
  bulkTags.value = ''
  applyFolder.value = false
  applyTags.value = false
  tagMode.value = 'replace'
  labelDialogOpen.value = true
}
function onBulkFolderInput(value: string) {
  bulkFolder.value = value
  if (value.length > 0 && !applyFolder.value) applyFolder.value = true
}
function onBulkTagsInput(value: string) {
  bulkTags.value = value
  if (value.length > 0 && !applyTags.value) applyTags.value = true
}
async function confirmBulkLabels() {
  const targets = labelableRows.value
  if (batch.value || !targets.length || (!applyFolder.value && !applyTags.value)) return
  const parsedTags = bulkTags.value
    .split('\n')
    .map((tag) => tag.trim())
    .filter(Boolean)
  const controller = new AbortController()
  batch.value = controller
  batchKind.value = 'labels'
  batchTotal.value = targets.length
  labelDialogOpen.value = false
  issue.value = message.value = ''
  count.value = 0
  const signal = AbortSignal.any([props.ctx.signal, controller.signal])
  let done = 0
  let failed = 0
  const updated = new Map<string, { folder: string; tags: string[]; version: number }>()
  try {
    for (const item of targets) {
      if (signal.aborted) break
      const nextFolder = applyFolder.value ? bulkFolder.value : (item.personal_folder ?? '')
      const existingTags = item.personal_tags ?? []
      const nextTags = applyTags.value
        ? tagMode.value === 'merge'
          ? [...new Set([...existingTags, ...parsedTags])]
          : parsedTags
        : existingTags
      try {
        const saved = await saveLabels({ ...props.ctx, signal }, item, nextFolder, nextTags)
        updated.set(item.id, saved)
        done++
      } catch {
        failed++
      }
      if (!signal.aborted) count.value = done + failed
    }
    if (!signal.aborted) {
      if (updated.size) {
        const patches: Array<{
          id: string
          personal_folder: string
          personal_tags: string[]
          personal_version: number
        }> = []
        rows.value = rows.value.map((item) => {
          const patch = updated.get(item.id)
          if (!patch) return item
          patches.push({
            id: item.id,
            personal_folder: patch.folder,
            personal_tags: patch.tags,
            personal_version: patch.version,
          })
          return {
            ...item,
            personal_folder: patch.folder,
            personal_tags: patch.tags,
            personal_version: patch.version,
          }
        })
        emit('updated', patches)
      }
      if (done) message.value = `Ordner/Tags für ${done} Datei(en) gespeichert.`
      if (failed) issue.value = `Ordner/Tags für ${failed} Datei(en) konnten nicht gespeichert werden.`
    }
  } finally {
    if (batch.value === controller) {
      batch.value = undefined
      batchKind.value = undefined
      batchTotal.value = 0
    }
  }
}
function onLibraryDragOver(event: DragEvent) {
  if (batch.value || !event.dataTransfer?.types.includes('Files')) return
  event.preventDefault()
  dropDragging.value = true
}
function onLibraryDragLeave(event: DragEvent) {
  const current = event.currentTarget as HTMLElement | null
  const related = event.relatedTarget as Node | null
  if (current && related && current.contains(related)) return
  dropDragging.value = false
}
function onLibraryDrop(event: DragEvent) {
  dropDragging.value = false
  if (batch.value) return
  const files = Array.from(event.dataTransfer?.files ?? [])
  if (!files.length) return
  event.preventDefault()
  dropQueue.value = files
  dropDialogOpen.value = true
}
async function confirmDropUpload() {
  const files = [...dropQueue.value]
  if (!files.length || batch.value) return
  dropDialogOpen.value = false
  dropQueue.value = []
  const controller = new AbortController()
  batch.value = controller
  batchKind.value = undefined
  batchTotal.value = files.length
  issue.value = message.value = ''
  count.value = 0
  const signal = AbortSignal.any([props.ctx.signal, controller.signal])
  let done = 0
  let failed = 0
  let lastError = ''
  try {
    for (const file of files) {
      if (signal.aborted) break
      try {
        await uploadDocument(
          props.ctx.client,
          props.ctx.session,
          config,
          { scope: 'personal', kind: 'material' },
          file,
          crypto.randomUUID(),
          signal,
        )
        done++
      } catch (cause) {
        failed++
        lastError = uploadFailure(cause)
      }
      if (!signal.aborted) count.value = done + failed
    }
    if (!signal.aborted) {
      if (done) {
        message.value = `${done} Datei(en) als persönliches Material hochgeladen.`
        localRevision.value++
      }
      if (failed) {
        issue.value = `${failed} Datei(en) konnten nicht hochgeladen werden${lastError ? `: ${lastError}` : '.'}`
      }
    }
  } finally {
    if (batch.value === controller) {
      batch.value = undefined
      batchKind.value = undefined
      batchTotal.value = 0
    }
  }
}
function startBulkDelete() {
  if (!canDeleteDocs.value || !selectedRows.value.length || batch.value) return
  issue.value = message.value = ''
  deleteTotal.value = selectedRows.value.length
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = [...selectedRows.value]
}
function startSinglePermanentDelete(item: LibraryFile) {
  if (!canDeleteDocs.value || batch.value) return
  issue.value = message.value = ''
  deleteTotal.value = 1
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = [item]
}
function onItemDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  rows.value = rows.value.filter((item) => item.id !== current.id)
  const remaining = new Set(selection.value)
  remaining.delete(current.id)
  selection.value = remaining
  emit('removed', [current.id], false)
  const rest = deleteQueue.value.slice(1)
  deleteQueue.value = rest
  if (!rest.length) {
    const finished = deleteDone.value
    clearSelection()
    message.value = `${finished} Datei(en) endgültig gelöscht.`
    localRevision.value++
  }
}
function onDeleteDialogOpen(open: boolean) {
  if (open) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  const finished = deleteDone.value
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  if (finished) {
    message.value = `${finished} Datei(en) endgültig gelöscht.`
    localRevision.value++
  }
}

async function load() {
  request?.abort()
  request = new AbortController()
  const signal = AbortSignal.any([props.ctx.signal, request.signal])
  loading.value = true
  error.value = undefined
  try {
    const page = await discoverFiles({ ...props.ctx, signal }, filters.value, more.value)
    if (signal.aborted) return
    const known = new Set(rows.value.map((row) => row.id))
    rows.value = [...rows.value, ...page.items.filter((item) => !known.has(item.id))]
    more.value = page.next_cursor ?? undefined
  } catch (cause) {
    if (!signal.aborted)
      error.value = (cause as { code?: string })?.code === '42501' ? 'denied' : 'unavailable'
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch([() => props.initialSearch, () => props.searchRevision], ([value], prev) => {
  if (prev && value !== filters.value.search) {
    filters.value = { ...filters.value, search: value }
  }
})

watch(
  () => props.ctx.session.user.id,
  (id, prev) => {
    if (prev && prev !== id) {
      filters.value = { search: '', tag: '', folder: '', kind: '', mine: false }
      scopeFilter.value = ''
      statusFilter.value = ''
      sort.value = 'date_desc'
    }
  },
)

watch(
  [() => props.ctx, () => ({ ...filters.value }), () => props.revision, localRevision],
  ([context], prev, cleanup) => {
    request?.abort()
    if (context !== prev?.[0]) {
      canDeleteDocs.value = false
      deleteAccessCheckedFor = undefined
      ensureDeleteAccess()
    }
    clearSelection()
    rows.value = []
    more.value = undefined
    error.value = undefined
    loading.value = true
    const timer = setTimeout(
      () => void load(),
      context === prev?.[0] && props.revision === prev?.[2] && localRevision.value === prev?.[3] ? 250 : 0,
    )
    cleanup(() => {
      clearTimeout(timer)
      request?.abort()
    })
  },
  { immediate: true },
)
</script>

<template>
  <div
    class="grid min-w-0 gap-4 rounded-2xl transition-colors"
    :class="dropDragging ? 'ring-2 ring-primary ring-offset-2' : ''"
    @dragover="onLibraryDragOver"
    @dragleave="onLibraryDragLeave"
    @drop="onLibraryDrop"
  >
    <p
      v-if="dropDragging"
      role="status"
      class="rounded-xl border border-dashed border-primary bg-accent/40 px-4 py-3 text-center text-sm font-medium"
    >
      Dateien hier ablegen, um sie als persönliches Material hochzuladen.
    </p>
    <FileFiltersBar
      v-model:search="filters.search"
      v-model:kind="filters.kind"
      v-model:scope-filter="scopeFilter"
      v-model:status-filter="statusFilter"
      v-model:folder="filters.folder"
      v-model:tag="filters.tag"
      v-model:mine="filters.mine"
      v-model:sort="sort"
      :has-rows="!!rows.length"
      :selecting="selecting"
      :selected-count="selection.size"
      :selected-size-label="selectedSizeLabel"
      :zip-eligible-count="zipEligibleRows.length"
      :can-archive-selected="!!archivableRows.length"
      :can-label-selected="!!labelableRows.length"
      :can-delete-docs="canDeleteDocs"
      :batch-active="!!batch"
      :batch-kind="batchKind"
      :batch-count="count"
      :batch-total="batchTotal"
      :folder-suggestions="folderSuggestions"
      :tag-suggestions="tagSuggestions"
      @start-select="startSelect"
      @select-all="selectAll"
      @clear-selection="resetSelection"
      @zip="zip"
      @label-selected="openLabelDialog"
      @archive-selected="openBulkArchive"
      @delete-selected="startBulkDelete"
      @export-csv="exportCsv"
      @export-json="exportJson"
      @cancel-select="clearSelection"
      @reset-filters="resetFilters"
    />
    <p v-if="issue" role="alert" class="text-danger">{{ issue }}</p>
    <p v-if="message" role="status">{{ message }}</p>
    <FileList
      v-if="sortedRows.length"
      :rows="sortedRows"
      :selecting="selecting"
      :selection="selection"
      :selected-id="selectedId"
      :batch-active="!!batch"
      selectable
      :can-delete-docs="canDeleteDocs"
      :soft-deletable-ids="softDeletableIds"
      @toggle="toggle"
      @toggle-all="toggleAll"
      @inspect="$emit('inspect', $event)"
      @soft-delete="openSingleArchive"
      @permanent-delete="startSinglePermanentDelete"
    />
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="error" :state="error" @retry="load" />
    <AsyncState v-else-if="!sortedRows.length" state="empty" message="Keine passenden Dateien gefunden." />
    <InfiniteSentinel v-else-if="more" @visible="load" />
  </div>
  <Dialog
    :open="dropDialogOpen && dropQueue.length > 0"
    title="Abgelegte Dateien hochladen?"
    :description="`${dropQueue.length} Datei(en) als persönliches Material hochladen.`"
    @update:open="(value: boolean) => !value && ((dropDialogOpen = false), (dropQueue = []))"
  >
    <ul class="grid gap-1 text-sm">
      <li v-for="file in dropQueue" :key="file.name + file.size" class="wrap-anywhere">
        {{ file.name }} ({{ fileSize(file.size) }})
      </li>
    </ul>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" @click="((dropDialogOpen = false), (dropQueue = []))">Abbrechen</Button>
        <Button :disabled="!!batch" @click="confirmDropUpload">Hochladen</Button>
      </div>
    </template>
  </Dialog>
  <Dialog
    :open="archiveDialogOpen && archiveTargets.length > 0"
    title="Dateien archivieren?"
    :description="
      (archiveTargets.length === 1
        ? `„${archiveTargets[0]!.original_name}“ wird für alle Zugriffsberechtigten archiviert.`
        : archiveTargets.length + ' Datei(en) werden für alle Zugriffsberechtigten archiviert.') +
      (archiveSkippedCount ? ' ' + archiveSkippedCount + ' ohne Archivrecht werden übersprungen.' : '')
    "
    @update:open="(value: boolean) => !value && ((archiveDialogOpen = false), (archiveTargets = []))"
  >
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button
          variant="outline"
          :disabled="!!batch"
          @click="((archiveDialogOpen = false), (archiveTargets = []))"
          >Abbrechen</Button
        >
        <Button variant="destructive" :disabled="!!batch || !archiveTargets.length" @click="confirmArchive">
          Archivierung bestätigen
        </Button>
      </div>
    </template>
  </Dialog>
  <Dialog
    :open="labelDialogOpen"
    title="Ordner und Tags zuweisen"
    :description="labelableRows.length + ' ausgewählte Datei(en) werden aktualisiert.'"
    @update:open="(value: boolean) => (labelDialogOpen = value)"
  >
    <div class="grid gap-3 text-sm">
      <Checkbox v-model="applyFolder" :disabled="!!batch">Ordner aktualisieren</Checkbox>
      <label class="grid gap-1 font-medium">
        Ordner (leer zum Entfernen)
        <Input
          :model-value="bulkFolder"
          maxlength="80"
          :disabled="!!batch"
          @update:model-value="onBulkFolderInput(String($event))"
        />
      </label>
      <Checkbox v-model="applyTags" :disabled="!!batch">Tags aktualisieren</Checkbox>
      <div v-if="applyTags" class="flex flex-wrap gap-2" role="group" aria-label="Tag-Modus">
        <Button
          type="button"
          size="sm"
          shape="pill"
          :variant="tagMode === 'replace' ? 'default' : 'outline'"
          :disabled="!!batch"
          @click="tagMode = 'replace'"
        >
          Ersetzen
        </Button>
        <Button
          type="button"
          size="sm"
          shape="pill"
          :variant="tagMode === 'merge' ? 'default' : 'outline'"
          :disabled="!!batch"
          @click="tagMode = 'merge'"
        >
          Hinzufügen (Zusammenführen)
        </Button>
      </div>
      <label class="grid gap-1 font-medium">
        Tags (einer pro Zeile{{ tagMode === 'replace' ? ', leer zum Entfernen' : '' }})
        <Textarea
          :model-value="bulkTags"
          rows="4"
          :disabled="!!batch"
          @update:model-value="onBulkTagsInput(String($event))"
        />
      </label>
    </div>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="!!batch" @click="labelDialogOpen = false">Abbrechen</Button>
        <Button
          :disabled="!!batch || (!applyFolder && !applyTags) || !labelableRows.length"
          @click="confirmBulkLabels"
        >
          Speichern
        </Button>
      </div>
    </template>
  </Dialog>
  <PermanentDeletionDialog
    v-if="canDeleteDocs && activeDeleteTarget"
    :key="activeDeleteTarget.id"
    :open="true"
    :ctx="ctx"
    kind="document"
    :target-id="activeDeleteTarget.id"
    :target-label="
      deleteTotal > 1
        ? `${deleteDone + 1} / ${deleteTotal}: ${activeDeleteTarget.original_name}`
        : activeDeleteTarget.original_name
    "
    @update:open="onDeleteDialogOpen"
    @deleted="onItemDeleted"
  />
</template>
