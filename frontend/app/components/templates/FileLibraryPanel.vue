<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileFiltersBar from '~/components/organisms/FileFiltersBar.vue'
import FileList from '~/components/organisms/FileList.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deletionAccess } from '~/lib/entity-removal'
import { fileArchive } from '~/lib/file-batch'
import {
  canArchiveFile,
  canManageLecturerFile,
  discoverFiles,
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
}>()

const issue = defineModel<string>('issue', { required: true })
const message = defineModel<string>('message', { required: true })
const loading = defineModel<boolean>('loading', { required: true })

defineEmits<{
  inspect: [item: LibraryFile]
}>()

const config = useRuntimeConfig().public
const filters = ref({
  search: props.initialSearch,
  kind: '',
  folder: '',
  tag: '',
  mine: false,
})
const rows = shallowRef<LibraryFile[]>([])
const more = shallowRef<DocumentCursor>()
const error = ref<'denied' | 'unavailable'>()
const selection = shallowRef<ReadonlySet<string>>(new Set())
const selecting = ref(false)
const count = ref(0)
const batch = shallowRef<AbortController>()
const canDeleteDocs = ref(false)
let deleteAccessCheckedFor: RequestContext | undefined
const localRevision = ref(0)
const archiveDialogOpen = ref(false)
const labelDialogOpen = ref(false)
const applyFolder = ref(true)
const applyTags = ref(true)
const bulkFolder = ref('')
const bulkTags = ref('')
const deleteQueue = shallowRef<LibraryFile[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
let advancingDelete = false
let request: AbortController | undefined

const selectedRows = computed(() => rows.value.filter((item) => selection.value.has(item.id)))
const zipEligibleRows = computed(() =>
  selectedRows.value.filter((item) => item.status === 'clean' && !!item.current_version_id),
)
const archivableRows = computed(() =>
  selectedRows.value.filter(
    (item) => canArchiveFile(props.ctx, item) || canManageLecturerFile(props.ctx, item),
  ),
)
const labelableRows = computed(() => selectedRows.value.filter((item) => item.personal_version !== undefined))
const activeDeleteTarget = computed(() => deleteQueue.value[0])

function ensureDeleteAccess() {
  const active = props.ctx
  if (deleteAccessCheckedFor === active) return
  deleteAccessCheckedFor = active
  void deletionAccess(active)
    .then((access) => {
      if (!active.signal.aborted && props.ctx === active)
        canDeleteDocs.value = access.can_admin && access.kinds.includes('document')
    })
    .catch(() => {})
}
function startSelect() {
  selecting.value = true
  ensureDeleteAccess()
}
function toggle(item: LibraryFile) {
  if (batch.value) return
  const next = new Set(selection.value)
  if (next.has(item.id)) next.delete(item.id)
  else next.add(item.id)
  selection.value = next
}
function selectAll() {
  selection.value = new Set(rows.value.map((row) => row.id))
}
function resetSelection() {
  selection.value = new Set()
}
function clearSelection() {
  batch.value?.abort()
  batch.value = undefined
  selecting.value = false
  archiveDialogOpen.value = false
  labelDialogOpen.value = false
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  advancingDelete = false
  selection.value = new Set()
}
function exportCsv() {
  const targets = selecting.value && selection.value.size ? selectedRows.value : rows.value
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
async function zip() {
  if (batch.value || !zipEligibleRows.value.length) return
  const controller = new AbortController()
  batch.value = controller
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
    if (batch.value === controller) batch.value = undefined
  }
}
async function confirmBulkArchive() {
  const targets = archivableRows.value
  if (batch.value || !targets.length) return
  const skipped = selectedRows.value.length - targets.length
  const controller = new AbortController()
  batch.value = controller
  archiveDialogOpen.value = false
  issue.value = message.value = ''
  count.value = 0
  const signal = AbortSignal.any([props.ctx.signal, controller.signal])
  let done = 0
  let failed = 0
  const archivedIds = new Set<string>()
  try {
    for (const item of targets) {
      if (signal.aborted) break
      try {
        await renameFile({ ...props.ctx, signal }, item, item.original_name, true, {
          managed: canManageLecturerFile(props.ctx, item),
        })
        archivedIds.add(item.id)
        done++
      } catch {
        failed++
      }
      if (!signal.aborted) count.value = done + failed
    }
    if (!signal.aborted) {
      rows.value = rows.value.filter((item) => !archivedIds.has(item.id))
      const remaining = new Set(selection.value)
      for (const id of archivedIds) remaining.delete(id)
      selection.value = remaining
      if (done) {
        const suffix = skipped ? ` (${skipped} übersprungen)` : ''
        message.value = `${done} Datei(en) archiviert${suffix}.`
        if (!failed) clearSelection()
      }
      if (failed) issue.value = `${failed} Datei(en) konnten nicht archiviert werden.`
    }
  } finally {
    if (batch.value === controller) batch.value = undefined
  }
}
function openLabelDialog() {
  if (!labelableRows.value.length || batch.value) return
  bulkFolder.value = ''
  bulkTags.value = ''
  applyFolder.value = true
  applyTags.value = true
  labelDialogOpen.value = true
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
      const nextTags = applyTags.value ? parsedTags : (item.personal_tags ?? [])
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
        rows.value = rows.value.map((item) => {
          const patch = updated.get(item.id)
          return patch
            ? {
                ...item,
                personal_folder: patch.folder,
                personal_tags: patch.tags,
                personal_version: patch.version,
              }
            : item
        })
      }
      if (done) message.value = `Ordner/Tags für ${done} Datei(en) gespeichert.`
      if (failed) issue.value = `Ordner/Tags für ${failed} Datei(en) konnten nicht gespeichert werden.`
    }
  } finally {
    if (batch.value === controller) batch.value = undefined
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
function onItemDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  rows.value = rows.value.filter((item) => item.id !== current.id)
  const remaining = new Set(selection.value)
  remaining.delete(current.id)
  selection.value = remaining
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

watch(
  () => props.ctx.session.user.id,
  (id, prev) => {
    if (prev && prev !== id) filters.value = { search: '', tag: '', folder: '', kind: '', mine: false }
  },
)

watch(
  [() => props.ctx, () => ({ ...filters.value }), () => props.revision, localRevision],
  ([context], prev, cleanup) => {
    request?.abort()
    if (context !== prev?.[0]) {
      canDeleteDocs.value = false
      deleteAccessCheckedFor = undefined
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
  <FileFiltersBar
    v-model:search="filters.search"
    v-model:kind="filters.kind"
    v-model:folder="filters.folder"
    v-model:tag="filters.tag"
    v-model:mine="filters.mine"
    :has-rows="!!rows.length"
    :selecting="selecting"
    :selected-count="selection.size"
    :zip-eligible-count="zipEligibleRows.length"
    :can-archive-selected="!!archivableRows.length"
    :can-label-selected="!!labelableRows.length"
    :can-delete-docs="canDeleteDocs"
    :batch-active="!!batch"
    :batch-count="count"
    @start-select="startSelect"
    @select-all="selectAll"
    @clear-selection="resetSelection"
    @zip="zip"
    @label-selected="openLabelDialog"
    @archive-selected="archiveDialogOpen = true"
    @delete-selected="startBulkDelete"
    @export-csv="exportCsv"
    @cancel-select="clearSelection"
  />
  <p v-if="issue" role="alert" class="text-danger">{{ issue }}</p>
  <p v-if="message" role="status">{{ message }}</p>
  <FileList
    v-if="rows.length"
    :rows="rows"
    :selecting="selecting"
    :selection="selection"
    :selected-id="selectedId"
    :batch-active="!!batch"
    @toggle="toggle"
    @inspect="$emit('inspect', $event)"
  />
  <AsyncState v-if="loading" state="loading" />
  <AsyncState v-else-if="error" :state="error" @retry="load" />
  <AsyncState v-else-if="!rows.length" state="empty" message="Keine passenden Dateien gefunden." />
  <InfiniteSentinel v-else-if="more" @visible="load" />
  <Dialog
    :open="archiveDialogOpen"
    title="Dateien archivieren?"
    :description="
      archivableRows.length +
      ' Datei(en) werden für alle Zugriffsberechtigten archiviert.' +
      (selectedRows.length > archivableRows.length
        ? ' ' + (selectedRows.length - archivableRows.length) + ' ohne Archivrecht werden übersprungen.'
        : '')
    "
    @update:open="(value: boolean) => (archiveDialogOpen = value)"
  >
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="!!batch" @click="archiveDialogOpen = false">Abbrechen</Button>
        <Button
          variant="destructive"
          :disabled="!!batch || !archivableRows.length"
          @click="confirmBulkArchive"
        >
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
      <label v-if="applyFolder" class="grid gap-1">
        Ordner (leer zum Entfernen)
        <Input v-model="bulkFolder" maxlength="80" :disabled="!!batch" />
      </label>
      <Checkbox v-model="applyTags" :disabled="!!batch">Tags aktualisieren</Checkbox>
      <label v-if="applyTags" class="grid gap-1">
        Tags (einer pro Zeile, leer zum Entfernen)
        <Textarea v-model="bulkTags" rows="4" :disabled="!!batch" />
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
