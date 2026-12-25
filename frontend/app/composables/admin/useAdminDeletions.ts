import { computed, onBeforeUnmount, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import type { ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import { useSelection } from '~/composables/useSelection'
import { type AdminContext, adminFailure } from '~/lib/admin'
import {
  deletionResources,
  deletionStatus,
  kindNames,
  resumeDeletionOperation,
  type Receipt,
  type ResourcePage,
} from '~/lib/admin-deletions'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { invalidateDeletionDomain, isDeletableKind, type DeletableKind } from '~/lib/entity-removal'
import { deCollator } from '~/lib/format-cache'
import { selectItem } from '~/lib/select-items'

export type DeletionTarget = { id: string; kind: DeletableKind; label: string }
export type DeletionSearchSnapshot = {
  cursor?: string
  items: ResourcePage['items']
  next_cursor: string | null
}
export type DeletionLogStatus = 'all' | 'pending' | 'failed' | 'completed'

export const DELETION_STATUS_LABELS: Record<Receipt['status'], string> = {
  pending: 'Ausstehend',
  failed: 'Fehlgeschlagen',
  completed: 'Abgeschlossen',
}

export interface UseAdminDeletionsOptions {
  getCtx: () => AdminContext
  notify: (payload: { title: string; description: string; color: 'success' | 'warning' | 'error' }) => void
}

export function useAdminDeletions(options: UseAdminDeletionsOptions) {
  const { getCtx, notify } = options
  const selection = useSelection()
  const shiftPressed = ref(false)
  const removing = shallowRef<DeletionTarget>()
  const queue = shallowRef<DeletionTarget[]>([])
  const queueIndex = ref(0)
  const state = shallowRef<Awaited<ReturnType<typeof deletionStatus>>>()
  const searchPages = shallowRef<DeletionSearchSnapshot[]>([])
  const error = ref<'unavailable' | 'denied'>()
  const searchError = ref(false)
  const refreshBusy = ref(false)
  const searchBusy = ref(false)
  const autoLoadPaused = ref(false)
  const resumingId = ref('')
  const resumeFeedback = ref<{ tone: 'success' | 'destructive'; text: string }>()
  const limit = ref(25)
  const kind = ref('')
  const query = ref('')
  const logSearch = ref('')
  const logStatus = ref<DeletionLogStatus>('all')
  const logKind = ref('')
  const copiedKey = ref('')
  let copyTimer: ReturnType<typeof setTimeout> | undefined
  onBeforeUnmount(() => clearTimeout(copyTimer))
  let searchToken = 0
  let advancingDelete = false
  let deletedInQueue = 0

  const hasPendingOperations = computed(() =>
    Boolean(state.value?.items.some((row) => row.status === 'pending')),
  )
  const logStatusItems = computed<ToggleGroupChoice[]>(() => {
    const items = state.value?.items ?? []
    return [
      { value: 'all', label: `Alle (${items.length})` },
      { value: 'pending', label: `Ausstehend (${items.filter((r) => r.status === 'pending').length})` },
      { value: 'failed', label: `Fehlgeschlagen (${items.filter((r) => r.status === 'failed').length})` },
      {
        value: 'completed',
        label: `Abgeschlossen (${items.filter((r) => r.status === 'completed').length})`,
      },
    ]
  })
  const logKinds = computed(() =>
    [...new Set((state.value?.items ?? []).map((row) => row.kind))].sort((a, b) =>
      deCollator.compare(kindNames[a] ?? a, kindNames[b] ?? b),
    ),
  )
  const filteredLog = computed(() => {
    const term = logSearch.value.trim().toLocaleLowerCase('de')
    return (state.value?.items ?? []).filter((row) => {
      if (logStatus.value !== 'all' && row.status !== logStatus.value) return false
      if (logKind.value && row.kind !== logKind.value) return false
      if (!term) return true
      return [
        row.operation_id,
        row.id,
        row.kind,
        kindNames[row.kind] ?? '',
        DELETION_STATUS_LABELS[row.status],
      ].some((val) => val.toLocaleLowerCase('de').includes(term))
    })
  })
  const sortedKinds = computed(() =>
    [...(state.value?.kinds ?? [])].sort((a, b) => deCollator.compare(kindNames[a] ?? a, kindNames[b] ?? b)),
  )
  const logKindItems = computed(() => [
    selectItem('Alle Typen', ''),
    ...logKinds.value.map((key) => selectItem(kindNames[key] ?? key, key)),
  ])
  const searchKindItems = computed(() => [
    selectItem('Datensatztyp auswählen', ''),
    ...sortedKinds.value.map((key) => selectItem(kindNames[key] ?? key, key)),
  ])
  const log = computed(() => filteredLog.value.slice(0, limit.value))
  const hasSearched = computed(() => searchPages.value.length > 0)
  const searchItems = computed(() => {
    const seen = new Set<string>()
    const merged: ResourcePage['items'] = []
    for (const snapshot of searchPages.value) {
      for (const item of snapshot.items) {
        if (!seen.has(item.id)) {
          seen.add(item.id)
          merged.push(item)
        }
      }
    }
    return merged
  })
  const deletableItems = computed(() =>
    searchItems.value.filter((item) => Boolean(item.can_delete) && isDeletableKind(item.kind)),
  )
  const deletableIds = computed(() => deletableItems.value.map((item) => item.id))
  const selectedIds = computed(() => selection.selected.value)
  const selectedSet = computed(() => selection.selectedSet.value)
  const selectedTargets = computed<DeletionTarget[]>(() =>
    deletableItems.value
      .filter((item) => selectedSet.value.has(item.id))
      .map((item) => ({ id: item.id, kind: item.kind as DeletableKind, label: item.label })),
  )
  const nextCursor = computed(() => searchPages.value.at(-1)?.next_cursor ?? null)

  function onLogStatusChange(value: unknown) {
    if (value === 'all' || value === 'pending' || value === 'failed' || value === 'completed') {
      logStatus.value = value
      limit.value = 25
    }
  }

  watch([logSearch, logKind], () => {
    limit.value = 25
  })

  async function copyValue(key: string, value: string) {
    if (!value) return
    try {
      await navigator.clipboard.writeText(value)
      copiedKey.value = key
      clearTimeout(copyTimer)
      copyTimer = setTimeout(() => {
        if (copiedKey.value === key) copiedKey.value = ''
      }, 2000)
    } catch {
      copiedKey.value = ''
    }
  }

  function clearSelection() {
    selection.clear()
  }

  function toggleSelection(id: string, checked: boolean) {
    const withShift = shiftPressed.value
    shiftPressed.value = false
    selection.toggle(id, { checked, shiftKey: withShift, orderedIds: deletableIds.value })
  }

  function selectAllDeletable() {
    selection.setAll(deletableIds.value)
  }

  function clearSearch() {
    searchToken++
    searchPages.value = []
    selection.clear()
    searchError.value = false
    autoLoadPaused.value = false
  }

  watch([kind, query], () => {
    clearSearch()
  })

  function exportLogCsv() {
    const items = filteredLog.value
    if (!items.length) return
    downloadCsv(
      'luminovia-loeschvorgaenge.csv',
      ['Vorgangs-ID', 'Datensatztyp', 'Technischer Typ', 'Datensatz-ID', 'Status'],
      items.map((row) => [
        row.operation_id,
        kindNames[row.kind] ?? row.kind,
        row.kind,
        row.id,
        DELETION_STATUS_LABELS[row.status],
      ]),
    )
  }

  function exportLogJson() {
    const items = filteredLog.value
    if (!items.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              exported_at: new Date().toISOString(),
              count: items.length,
              operations: items,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      'luminovia-loeschvorgaenge.json',
    )
  }

  function exportSearchCsv() {
    const targets = selectedIds.value.length
      ? searchItems.value.filter((item) => selectedSet.value.has(item.id))
      : searchItems.value
    if (!targets.length) return
    downloadCsv(
      'luminovia-loeschkandidaten.csv',
      ['Bezeichnung', 'Typ', 'Eigentümer', 'Datensatz-ID', 'Löschbar'],
      targets.map((item) => [
        item.label,
        kindNames[item.kind] ?? item.kind,
        item.owner_label,
        item.id,
        item.can_delete ? 'Ja' : 'Nein',
      ]),
    )
  }

  function exportSearchJson() {
    const targets = selectedIds.value.length
      ? searchItems.value.filter((item) => selectedSet.value.has(item.id))
      : searchItems.value
    if (!targets.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              exported_at: new Date().toISOString(),
              count: targets.length,
              items: targets,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      'luminovia-loeschkandidaten.json',
    )
  }

  function fail(cause: unknown) {
    state.value = undefined
    queue.value = []
    removing.value = undefined
    clearSearch()
    error.value = adminFailure(cause)
  }

  async function refresh() {
    const ctx = getCtx()
    if (refreshBusy.value || ctx.signal.aborted) return
    refreshBusy.value = true
    error.value = undefined
    try {
      if (!navigator.onLine) throw new Error('offline')
      const next = await deletionStatus(ctx)
      if (ctx.signal.aborted) return
      state.value = next
      if (kind.value && !next.kinds.includes(kind.value)) kind.value = ''
    } catch (cause) {
      if (!ctx.signal.aborted) {
        const kindError = adminFailure(cause)
        if (kindError === 'denied' || !state.value) fail(cause)
        else error.value = kindError
      }
    } finally {
      refreshBusy.value = false
    }
  }

  function startQueue() {
    if (!selectedTargets.value.length) return
    advancingDelete = false
    deletedInQueue = 0
    queue.value = [...selectedTargets.value]
    queueIndex.value = 0
    removing.value = queue.value[0]
  }

  function removeSingle(target: DeletionTarget) {
    queue.value = []
    removing.value = target
  }

  function stopQueue() {
    const finished = deletedInQueue
    const hadDeleted = finished > 0
    queue.value = []
    queueIndex.value = 0
    removing.value = undefined
    deletedInQueue = 0
    advancingDelete = false
    if (hadDeleted) {
      notify({
        title: 'Löschwarteschlange abgeschlossen',
        description: `${finished} Datensatz/Datensätze endgültig gelöscht.`,
        color: 'success',
      })
      clearSearch()
      void refresh()
    }
  }

  function skipQueueItem() {
    if (!queue.value.length) return
    advancingDelete = true
    const nextIndex = queueIndex.value + 1
    if (nextIndex < queue.value.length) {
      queueIndex.value = nextIndex
      removing.value = queue.value[nextIndex]
    } else {
      stopQueue()
    }
  }

  function done() {
    const finished = removing.value
    if (finished) {
      invalidateDeletionDomain(finished.kind)
      selection.toggle(finished.id, false)
      searchPages.value = searchPages.value.map((snapshot) => ({
        ...snapshot,
        items: snapshot.items.filter((item) => item.id !== finished.id),
      }))
    }
    if (queue.value.length) {
      deletedInQueue++
      advancingDelete = true
      const nextIndex = queueIndex.value + 1
      if (nextIndex < queue.value.length) {
        queueIndex.value = nextIndex
        removing.value = queue.value[nextIndex]
        void refresh()
        return
      }
      stopQueue()
      return
    }
    removing.value = undefined
    void refresh()
  }

  function onDialogOpen(value: boolean) {
    if (!value) {
      if (advancingDelete) {
        advancingDelete = false
        return
      }
      if (queue.value.length) {
        stopQueue()
      } else {
        removing.value = undefined
      }
    }
  }

  async function search(cursor?: string) {
    const ctx = getCtx()
    if (!kind.value || searchBusy.value || ctx.signal.aborted) return
    const append = cursor !== undefined
    const token = append ? searchToken : ++searchToken
    searchBusy.value = true
    searchError.value = false
    if (!append) {
      searchPages.value = []
      selection.clear()
      autoLoadPaused.value = false
    }
    try {
      const result = await deletionResources(ctx, kind.value, query.value, cursor)
      if (ctx.signal.aborted || token !== searchToken) return
      const snapshot: DeletionSearchSnapshot = {
        cursor,
        items: result.items,
        next_cursor: result.next_cursor,
      }
      searchPages.value = append ? [...searchPages.value, snapshot] : [snapshot]
      autoLoadPaused.value = false
    } catch (cause) {
      if (ctx.signal.aborted || token !== searchToken) return
      const kindError = adminFailure(cause)
      if (kindError === 'denied') fail(cause)
      else if (append) searchError.value = true
      else fail(cause)
    } finally {
      if (token === searchToken) searchBusy.value = false
    }
  }

  function previousSearchPage() {
    if (searchBusy.value || searchPages.value.length <= 1) return
    searchPages.value = searchPages.value.slice(0, -1)
    selection.setAll(selection.selected.value.filter((id) => deletableIds.value.includes(id)))
    searchError.value = false
    autoLoadPaused.value = true
  }

  function resetSearchToFirst() {
    if (searchBusy.value || searchPages.value.length <= 1) return
    searchPages.value = searchPages.value.slice(0, 1)
    selection.setAll(selection.selected.value.filter((id) => deletableIds.value.includes(id)))
    searchError.value = false
    autoLoadPaused.value = true
  }

  function resumeAutoLoad() {
    if (!nextCursor.value || searchBusy.value) return
    autoLoadPaused.value = false
    void search(nextCursor.value)
  }

  let timer: ReturnType<typeof setInterval> | undefined
  function stopPolling() {
    if (timer) {
      clearInterval(timer)
      timer = undefined
    }
  }
  function poll() {
    if (
      hasPendingOperations.value &&
      document.visibilityState === 'visible' &&
      !searchBusy.value &&
      !removing.value &&
      !resumingId.value
    )
      void refresh()
  }
  function syncPolling() {
    if (hasPendingOperations.value && !getCtx().signal.aborted) {
      if (!timer) timer = setInterval(poll, 30000)
    } else {
      stopPolling()
    }
  }

  async function resumeOperation(row: Receipt) {
    const ctx = getCtx()
    if (resumingId.value || ctx.signal.aborted || row.status === 'completed' || !isDeletableKind(row.kind))
      return
    resumingId.value = row.operation_id
    resumeFeedback.value = undefined
    try {
      const result = await resumeDeletionOperation(ctx, row)
      if (ctx.signal.aborted) return
      const text =
        result.status === 'completed'
          ? 'Löschvorgang abgeschlossen.'
          : result.status === 'pending'
            ? 'Löschvorgang wird fortgesetzt.'
            : 'Löschvorgang erneut angestoßen (Status: fehlgeschlagen).'
      resumeFeedback.value = { tone: 'success', text }
      if (result.status === 'completed') invalidateDeletionDomain(row.kind)
      notify({
        title: result.status === 'completed' ? 'Löschvorgang abgeschlossen' : 'Löschvorgang aktualisiert',
        description: text,
        color: result.status === 'failed' ? 'warning' : 'success',
      })
      await refresh()
    } catch (cause) {
      if (ctx.signal.aborted) return
      const text =
        adminFailure(cause) === 'denied'
          ? 'Keine Berechtigung zum Fortsetzen dieses Löschvorgangs.'
          : 'Löschvorgang konnte nicht fortgesetzt werden. Bitte erneut prüfen.'
      resumeFeedback.value = { tone: 'destructive', text }
      notify({ title: 'Fortsetzen fehlgeschlagen', description: text, color: 'error' })
    } finally {
      if (!ctx.signal.aborted) resumingId.value = ''
    }
  }

  watch(hasPendingOperations, () => syncPolling())
  onMounted(() => {
    void refresh()
    document.addEventListener('visibilitychange', poll)
  })
  onUnmounted(() => {
    stopPolling()
    document.removeEventListener('visibilitychange', poll)
  })

  return {
    state,
    error,
    searchError,
    refreshBusy,
    searchBusy,
    autoLoadPaused,
    resumingId,
    resumeFeedback,
    limit,
    kind,
    query,
    logSearch,
    logStatus,
    logKind,
    copiedKey,
    shiftPressed,
    removing,
    queue,
    queueIndex,
    searchPages,
    logStatusItems,
    filteredLog,
    logKindItems,
    searchKindItems,
    log,
    hasSearched,
    searchItems,
    deletableItems,
    selectedIds,
    selectedSet,
    selectedTargets,
    nextCursor,
    onLogStatusChange,
    copyValue,
    clearSelection,
    toggleSelection,
    selectAllDeletable,
    exportLogCsv,
    exportLogJson,
    exportSearchCsv,
    exportSearchJson,
    refresh,
    startQueue,
    removeSingle,
    stopQueue,
    skipQueueItem,
    done,
    onDialogOpen,
    search,
    previousSearchPage,
    resetSearchToFirst,
    resumeAutoLoad,
    resumeOperation,
  }
}
