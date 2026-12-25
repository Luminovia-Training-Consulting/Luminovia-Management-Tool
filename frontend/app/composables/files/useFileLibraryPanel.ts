import { computed, ref, shallowRef, watch, type ModelRef } from 'vue'
import type { FileBatchKind, FileSortOrder } from '~/components/organisms/FileFiltersBar.vue'
import { downloadCsv } from '~/lib/csv-export'
import { downloadDocument, saveBlob } from '~/lib/document-download'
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
import {
  invalidatePortalQueriesForUser,
  peekPortalQuery,
  portalDomainKey,
  swrPortalQuery,
} from '~/lib/query-client'
import type { RequestContext } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

const FILES_CACHE_PREFIX = 'files:discovery'
const FILES_TTL_MS = 30_000

export type FileDropKind = 'material' | 'cv' | 'certificate' | 'contract' | 'invoice'
export type FileTagMode = 'replace' | 'merge'
export type FileLabelPatch = {
  id: string
  personal_folder: string
  personal_tags: string[]
  personal_version: number
}

interface CachedDiscoveryPage {
  items: LibraryFile[]
  next_cursor: DocumentCursor | null
}

export interface FileLibraryPanelProps {
  ctx: RequestContext
  selectedId?: string
  revision: number
  initialSearch: string
  searchRevision?: number
  teaching?: boolean
}

export interface FileLibraryPanelDeps {
  config: Parameters<typeof downloadDocument>[0]['config']
  issue: ModelRef<string>
  message: ModelRef<string>
  loading: ModelRef<boolean>
  onRemoved: (ids: string[], archived: boolean) => void
  onUpdated: (patches: FileLabelPatch[]) => void
}

export function useFileLibraryPanel(props: FileLibraryPanelProps, deps: FileLibraryPanelDeps) {
  const { config, issue, message, loading, onRemoved, onUpdated } = deps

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
  const tagMode = ref<FileTagMode>('replace')
  const bulkFolder = ref('')
  const bulkTags = ref('')
  const deleteQueue = shallowRef<LibraryFile[]>([])
  const deleteTotal = ref(0)
  const deleteDone = ref(0)
  const deleteSkipped = ref(0)
  const dropDragging = ref(false)
  const dropQueue = shallowRef<File[]>([])
  const dropDialogOpen = ref(false)
  const dropKind = ref<FileDropKind>('material')
  const dropFolder = ref('')
  let advancingDelete = false
  let paginated = false
  let activeCacheKey = ''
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
  const labelableRows = computed(() =>
    selectedRows.value.filter((item) => item.personal_version !== undefined),
  )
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
    deleteSkipped.value = 0
    advancingDelete = false
    lastToggledId = undefined
    selection.value = new Set()
  }

  async function downloadRow(item: LibraryFile) {
    if (!item.current_version_id || item.status !== 'clean' || batch.value) return
    issue.value = message.value = ''
    try {
      await downloadDocument({
        ...props.ctx,
        config,
        documentId: item.id,
        expectedVersionId: item.current_version_id,
        ownerId: item.owner_id,
        roomId: item.room_id ?? undefined,
      })
    } catch {
      if (!props.ctx.signal.aborted) issue.value = 'Datei konnte nicht heruntergeladen werden.'
    }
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
    const signal = abortSignalAny([props.ctx.signal, controller.signal])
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
    const signal = abortSignalAny([props.ctx.signal, controller.signal])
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
        if (removedIds.size) {
          invalidatePortalQueriesForUser(props.ctx.session.user.id, FILES_CACHE_PREFIX)
          onRemoved([...removedIds], true)
        }
        if (done) {
          const suffix = skipped ? ` (${skipped} übersprungen)` : ''
          message.value = `${done} Datei(en) archiviert${suffix}.`
          if (!failed && !remaining.size) clearSelection()
        }
        if (failed) issue.value = `${failed} Datei(en) konnten nicht archiviert werden.`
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
  function closeArchiveDialog() {
    archiveDialogOpen.value = false
    archiveTargets.value = []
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
    const signal = abortSignalAny([props.ctx.signal, controller.signal])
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
          const patches: FileLabelPatch[] = []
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
          invalidatePortalQueriesForUser(props.ctx.session.user.id, FILES_CACHE_PREFIX)
          onUpdated(patches)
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
    dropKind.value = 'material'
    dropFolder.value = ''
    dropDialogOpen.value = true
  }
  function closeDropDialog() {
    dropDialogOpen.value = false
    dropQueue.value = []
    dropKind.value = 'material'
    dropFolder.value = ''
  }

  async function confirmDropUpload() {
    const files = [...dropQueue.value]
    if (!files.length || batch.value) return
    const selectedKind = dropKind.value
    const folderName = dropFolder.value.trim()
    closeDropDialog()
    const controller = new AbortController()
    batch.value = controller
    batchKind.value = undefined
    batchTotal.value = files.length
    issue.value = message.value = ''
    count.value = 0
    const signal = abortSignalAny([props.ctx.signal, controller.signal])
    let done = 0
    let failed = 0
    let labelFailed = 0
    let lastError = ''
    try {
      for (const file of files) {
        if (signal.aborted) break
        try {
          const uploaded = await uploadDocument(
            props.ctx.client,
            props.ctx.session,
            config,
            { scope: 'personal', kind: selectedKind },
            file,
            safeRandomUuid(),
            signal,
          )
          if (folderName) {
            try {
              const target: LibraryFile = {
                id: uploaded.id,
                owner_id: uploaded.owner_id,
                uploaded_by: props.ctx.session.user.id,
                scope: 'personal',
                kind: uploaded.kind,
                room_id: null,
                job_id: null,
                original_name: file.name,
                mime_type: file.type || 'application/octet-stream',
                size_bytes: file.size,
                status: uploaded.status,
                current_version_id: uploaded.current_version_id,
                created_at: new Date().toISOString(),
                deleted_at: null,
                personal_version: 0,
              }
              await saveLabels({ ...props.ctx, signal }, target, folderName, [])
            } catch {
              labelFailed++
            }
          }
          done++
        } catch (cause) {
          failed++
          lastError = uploadFailure(cause)
        }
        if (!signal.aborted) count.value = done + failed
      }
      if (!signal.aborted) {
        if (done) {
          const kindLabel = kinds[selectedKind] ?? selectedKind
          invalidatePortalQueriesForUser(props.ctx.session.user.id, FILES_CACHE_PREFIX)
          message.value = folderName
            ? `${done} Datei(en) als ${kindLabel} in „${folderName}“ hochgeladen.`
            : `${done} Datei(en) als ${kindLabel} hochgeladen.`
          localRevision.value++
        }
        const issues: string[] = []
        if (failed) {
          issues.push(
            `${failed} Datei(en) konnten nicht hochgeladen werden${lastError ? `: ${lastError}` : '.'}`,
          )
        }
        if (labelFailed) issues.push(`${labelFailed} Ordner-Zuweisung(en) konnten nicht gespeichert werden.`)
        if (issues.length) issue.value = issues.join(' ')
      }
    } finally {
      if (batch.value === controller) {
        batch.value = undefined
        batchKind.value = undefined
        batchTotal.value = 0
      }
    }
  }

  function formatDeleteSummary(done: number, skipped: number) {
    if (!done && !skipped) return ''
    const parts = [`${done} Datei(en) endgültig gelöscht`]
    if (skipped) parts.push(`${skipped} übersprungen`)
    return `${parts.join(', ')}.`
  }
  function startBulkDelete() {
    if (!canDeleteDocs.value || !selectedRows.value.length || batch.value) return
    issue.value = message.value = ''
    deleteTotal.value = selectedRows.value.length
    deleteDone.value = 0
    deleteSkipped.value = 0
    advancingDelete = false
    deleteQueue.value = [...selectedRows.value]
  }
  function startSinglePermanentDelete(item: LibraryFile) {
    if (!canDeleteDocs.value || batch.value) return
    issue.value = message.value = ''
    deleteTotal.value = 1
    deleteDone.value = 0
    deleteSkipped.value = 0
    advancingDelete = false
    deleteQueue.value = [item]
  }
  function finishDeleteQueue(finished: number, skipped: number) {
    clearSelection()
    const summary = formatDeleteSummary(finished, skipped)
    if (summary) message.value = summary
    if (finished) {
      invalidatePortalQueriesForUser(props.ctx.session.user.id, FILES_CACHE_PREFIX)
      localRevision.value++
    }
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
    onRemoved([current.id], false)
    const rest = deleteQueue.value.slice(1)
    deleteQueue.value = rest
    if (!rest.length) {
      finishDeleteQueue(deleteDone.value, deleteSkipped.value)
    }
  }
  function onItemSkipped() {
    if (deleteQueue.value.length <= 1) return
    advancingDelete = false
    deleteSkipped.value++
    const rest = deleteQueue.value.slice(1)
    deleteQueue.value = rest
    if (!rest.length) {
      finishDeleteQueue(deleteDone.value, deleteSkipped.value)
    }
  }
  function onDeleteDialogOpen(open: boolean) {
    if (open) return
    if (advancingDelete) {
      advancingDelete = false
      return
    }
    const finished = deleteDone.value
    const skipped = deleteSkipped.value
    deleteQueue.value = []
    deleteTotal.value = 0
    deleteDone.value = 0
    deleteSkipped.value = 0
    const summary = formatDeleteSummary(finished, skipped)
    if (summary) message.value = summary
    if (finished) {
      invalidatePortalQueriesForUser(props.ctx.session.user.id, FILES_CACHE_PREFIX)
      localRevision.value++
    }
  }

  function discoveryLogicalKey() {
    const { search, kind, folder, tag, mine } = filters.value
    return `${FILES_CACHE_PREFIX}:${JSON.stringify([search, kind, folder, tag, mine])}`
  }

  async function load(append = false) {
    request?.abort()
    request = new AbortController()
    const signal = abortSignalAny([props.ctx.signal, request.signal])
    const logicalKey = discoveryLogicalKey()
    const cacheKeyId = `${props.ctx.session.user.id}:${logicalKey}`
    const cacheKey = portalDomainKey(props.ctx.session.user.id, logicalKey)
    activeCacheKey = cacheKeyId
    error.value = undefined
    if (!append) {
      if (!rows.value.length) loading.value = true
      paginated = false
      try {
        const page = await swrPortalQuery<CachedDiscoveryPage>(
          cacheKey,
          FILES_TTL_MS,
          async (loaderSignal) => {
            const result = await discoverFiles({ ...props.ctx, signal: loaderSignal }, filters.value)
            return { items: result.items, next_cursor: result.next_cursor }
          },
          (fresh) => {
            if (signal.aborted || activeCacheKey !== cacheKeyId || paginated) return
            rows.value = fresh.items
            more.value = fresh.next_cursor ?? undefined
          },
          signal,
        )
        if (signal.aborted || activeCacheKey !== cacheKeyId) return
        rows.value = page.items
        more.value = page.next_cursor ?? undefined
      } catch (cause) {
        if (!signal.aborted)
          error.value = (cause as { code?: string })?.code === '42501' ? 'denied' : 'unavailable'
      } finally {
        if (!signal.aborted) loading.value = false
      }
      return
    }
    if (!more.value) return
    loading.value = true
    try {
      const page = await discoverFiles({ ...props.ctx, signal }, filters.value, more.value)
      if (signal.aborted || activeCacheKey !== cacheKeyId) return
      paginated = true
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
    if (prev && value !== filters.value.search) filters.value = { ...filters.value, search: value }
  })

  watch(
    () => props.ctx.session.user.id,
    (id, prev) => {
      if (prev && prev !== id) {
        filters.value = { search: '', kind: '', folder: '', tag: '', mine: false }
        scopeFilter.value = ''
        statusFilter.value = ''
        sort.value = 'date_desc'
      }
    },
  )

  watch(
    [() => props.ctx, () => ({ ...filters.value }), () => props.revision, localRevision],
    ([context, , revision, localRev], prev, cleanup) => {
      request?.abort()
      const userChanged = context !== prev?.[0]
      const forcedRefresh =
        prev !== undefined && !userChanged && (revision !== prev[2] || localRev !== prev[3])
      if (userChanged) {
        canDeleteDocs.value = false
        deleteAccessCheckedFor = undefined
        ensureDeleteAccess()
      }
      clearSelection()
      error.value = undefined
      paginated = false
      const logicalKey = discoveryLogicalKey()
      const cacheKeyId = `${context.session.user.id}:${logicalKey}`
      const cacheKey = portalDomainKey(context.session.user.id, logicalKey)
      activeCacheKey = cacheKeyId
      if (forcedRefresh) invalidatePortalQueriesForUser(context.session.user.id, FILES_CACHE_PREFIX)
      const cached = forcedRefresh ? undefined : peekPortalQuery<CachedDiscoveryPage>(cacheKey)
      if (cached) {
        rows.value = cached.items
        more.value = cached.next_cursor ?? undefined
        loading.value = false
      } else {
        rows.value = []
        more.value = undefined
        loading.value = true
      }
      const timer = setTimeout(
        () => void load(false),
        context === prev?.[0] && revision === prev?.[2] && localRev === prev?.[3] ? 250 : 0,
      )
      cleanup(() => {
        clearTimeout(timer)
        request?.abort()
      })
    },
    { immediate: true },
  )

  const dropKindItems = computed<PortalSelectItem[]>(() => [
    selectItem('Material', 'material'),
    selectItem('Lebenslauf', 'cv'),
    selectItem('Zertifikat', 'certificate'),
    selectItem('Vertrag (nur PDF)', 'contract'),
    ...(props.teaching ? [selectItem('Rechnung (nur PDF)', 'invoice')] : []),
  ])
  function setDropKind(value: unknown) {
    if (
      value === 'material' ||
      value === 'cv' ||
      value === 'certificate' ||
      value === 'contract' ||
      (value === 'invoice' && props.teaching)
    ) {
      dropKind.value = value
    }
  }

  return {
    filters,
    scopeFilter,
    statusFilter,
    sort,
    rows,
    more,
    error,
    selection,
    selecting,
    count,
    batchKind,
    batchTotal,
    batch,
    canDeleteDocs,
    archiveDialogOpen,
    archiveTargets,
    labelDialogOpen,
    applyFolder,
    applyTags,
    tagMode,
    bulkFolder,
    bulkTags,
    deleteQueue,
    deleteTotal,
    deleteDone,
    deleteSkipped,
    dropDragging,
    dropQueue,
    dropDialogOpen,
    dropKind,
    dropFolder,
    folderSuggestions,
    tagSuggestions,
    sortedRows,
    selectedSizeLabel,
    zipEligibleRows,
    softDeletableIds,
    archivableRows,
    labelableRows,
    activeDeleteTarget,
    archiveSkippedCount,
    dropKindItems,
    resetFilters,
    startSelect,
    toggle,
    toggleAll,
    selectAll,
    resetSelection,
    clearSelection,
    downloadRow,
    exportCsv,
    exportJson,
    zip,
    openBulkArchive,
    openSingleArchive,
    closeArchiveDialog,
    confirmArchive,
    openLabelDialog,
    onBulkFolderInput,
    onBulkTagsInput,
    confirmBulkLabels,
    onLibraryDragOver,
    onLibraryDragLeave,
    onLibraryDrop,
    closeDropDialog,
    confirmDropUpload,
    startBulkDelete,
    startSinglePermanentDelete,
    onItemDeleted,
    onItemSkipped,
    onDeleteDialogOpen,
    load,
    setDropKind,
  }
}
