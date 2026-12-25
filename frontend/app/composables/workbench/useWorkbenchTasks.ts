import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import type { ScopedRpc } from '~/lib/scoped-rpc'
import { selectItem } from '~/lib/select-items'
import {
  bulkUpdateWorkTaskState,
  listWorkTasks,
  saveWorkTask,
  type WorkTaskItem,
  type WorkTaskScope,
  type WorkTaskState,
} from '~/lib/work-tasks'
import type { WorkAssigneeOption } from '../../../shared/generated/rust'

export const WORK_TASK_STATE_LABELS: Record<WorkTaskState, string> = {
  open: 'Offen',
  doing: 'In Bearbeitung',
  done: 'Erledigt',
  cancelled: 'Abgebrochen',
}

export const WORK_TASK_STATE_COLORS: Record<WorkTaskState, 'warning' | 'info' | 'success' | 'error'> = {
  open: 'warning',
  doing: 'info',
  done: 'success',
  cancelled: 'error',
}

export function isWorkTaskOverdue(row: WorkTaskItem): boolean {
  return (
    Boolean(row.due_at) &&
    row.state !== 'done' &&
    row.state !== 'cancelled' &&
    Date.parse(row.due_at!) < Date.now()
  )
}

export interface UseWorkbenchTasksOptions {
  allowedBase: ComputedRef<boolean>
  hasDetailQuery: ComputedRef<boolean>
  activeTab: Readonly<{ value: string }>
  sessionUserId: ComputedRef<string | undefined>
  sessionUserLabel: ComputedRef<string>
  makeRpc: (ctx: AdminContext | undefined, signal: AbortSignal) => ScopedRpc | undefined
  fetchAssignees: (rpc: ScopedRpc) => Promise<WorkAssigneeOption[]>
}

export function useWorkbenchTasks(options: UseWorkbenchTasksOptions) {
  const { allowedBase, hasDetailQuery, activeTab, sessionUserId, sessionUserLabel, makeRpc, fetchAssignees } =
    options

  const tasks = shallowRef<WorkTaskItem[]>([])
  const nextCursor = shallowRef<{ before_at: string; before_id: string } | null>(null)
  const loadingTasks = ref(false)
  const busy = ref(false)
  const taskError = ref<'unavailable' | 'denied'>()
  const notice = ref('')
  const actionError = ref('')
  const search = ref('')
  const stateFilter = ref<'all' | WorkTaskState>('all')
  const onlyOverdue = ref(false)
  const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
  const cancelConfirmTargets = shallowRef<WorkTaskItem[]>([])
  const editorOpen = ref(false)
  const editingTask = shallowRef<WorkTaskItem>()
  const draftTitle = ref('')
  const draftDescription = ref('')
  const draftState = ref<WorkTaskState>('open')
  const draftScope = ref<WorkTaskScope>('operations')
  const draftDueDate = ref('')
  const draftAssigneeId = ref('')
  const assigneeOptions = shallowRef<WorkAssigneeOption[]>([])
  const assigneesLoaded = ref(false)
  const assigneesLoading = ref(false)

  let loadController: AbortController | undefined
  let actionController: AbortController | undefined
  let assigneeController: AbortController | undefined
  onScopeDispose(() => {
    loadController?.abort()
    actionController?.abort()
    assigneeController?.abort()
  })

  const visibleTasks = computed(() => {
    const term = search.value.trim().toLocaleLowerCase('de')
    return tasks.value.filter((row) => {
      if (stateFilter.value !== 'all' && row.state !== stateFilter.value) return false
      if (onlyOverdue.value && !isWorkTaskOverdue(row)) return false
      if (!term) return true
      return [row.title, row.description, row.assignee_name ?? row.display_name ?? '', row.kind ?? '']
        .join(' ')
        .toLocaleLowerCase('de')
        .includes(term)
    })
  })

  const selectedRows = computed(() => visibleTasks.value.filter((row) => selectedIds.value.has(row.id)))
  const stateCounts = computed(() => ({
    all: tasks.value.length,
    open: tasks.value.filter((row) => row.state === 'open').length,
    doing: tasks.value.filter((row) => row.state === 'doing').length,
    done: tasks.value.filter((row) => row.state === 'done').length,
    cancelled: tasks.value.filter((row) => row.state === 'cancelled').length,
  }))
  const overdueCount = computed(() => tasks.value.filter(isWorkTaskOverdue).length)

  watch(visibleTasks, (list) => {
    if (!selectedIds.value.size) return
    const valid = new Set(list.map((item) => item.id))
    const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
    if (next.size !== selectedIds.value.size) selectedIds.value = next
  })

  async function loadTasks(append = false, ctx?: AdminContext) {
    if (!allowedBase.value || hasDetailQuery.value) return
    const keepStale = !append && tasks.value.length > 0 && !taskError.value
    loadController?.abort()
    const controller = new AbortController()
    loadController = controller
    const rpc = makeRpc(ctx, controller.signal)
    if (!rpc) {
      tasks.value = []
      taskError.value = 'denied'
      return
    }
    loadingTasks.value = true
    taskError.value = undefined
    if (!append) actionError.value = ''
    try {
      const cursor = append ? nextCursor.value : null
      const page = await listWorkTasks(rpc, {
        state: stateFilter.value === 'all' ? null : stateFilter.value,
        beforeAt: cursor?.before_at ?? null,
        beforeId: cursor?.before_id ?? null,
        limit: 50,
      })
      if (controller.signal.aborted) return
      if (append) {
        const seen = new Set(tasks.value.map((item) => item.id))
        tasks.value = [...tasks.value, ...page.items.filter((item) => !seen.has(item.id))]
      } else {
        tasks.value = page.items
      }
      nextCursor.value = page.next
    } catch (error) {
      if (controller.signal.aborted) return
      const kind = adminFailure(error)
      if (kind === 'denied' || !keepStale) {
        tasks.value = []
        taskError.value = kind
      } else {
        actionError.value = 'Aktualisierung fehlgeschlagen. Bestehende Aufgaben bleiben sichtbar.'
      }
    } finally {
      if (loadController === controller) {
        loadController = undefined
        loadingTasks.value = false
      }
    }
  }

  watch(
    [() => allowedBase.value, () => hasDetailQuery.value, () => activeTab.value, sessionUserId, stateFilter],
    ([allowed, detailMode, tab, userId]) => {
      if (!allowed || detailMode || tab !== 'tasks' || !userId) return
      void loadTasks(false)
    },
    { immediate: true },
  )

  function toggleSelect(id: string) {
    const next = new Set(selectedIds.value)
    if (next.has(id)) next.delete(id)
    else next.add(id)
    selectedIds.value = next
  }

  function selectAllVisible() {
    selectedIds.value = new Set(visibleTasks.value.map((row) => row.id))
  }

  function clearSelection() {
    selectedIds.value = new Set()
  }

  function requestTransition(targets: WorkTaskItem[], nextState: WorkTaskState) {
    if (!targets.length || busy.value) return
    if (nextState === 'cancelled') {
      cancelConfirmTargets.value = targets
      return
    }
    void executeBulkState(targets, nextState)
  }

  async function executeBulkState(targets: WorkTaskItem[], nextState: WorkTaskState) {
    if (!targets.length || busy.value) return
    actionController?.abort()
    const controller = new AbortController()
    actionController = controller
    const rpc = makeRpc(undefined, controller.signal)
    if (!rpc) return
    busy.value = true
    notice.value = ''
    actionError.value = ''
    try {
      const updated = await bulkUpdateWorkTaskState(
        rpc,
        targets.map((item) => ({ id: item.id, version: item.version })),
        nextState,
      )
      if (controller.signal.aborted) return
      invalidateDomainQueries('dashboard', 'workbench', 'tasks')
      clearSelection()
      notice.value = `${updated} Aufgabe(n) auf „${WORK_TASK_STATE_LABELS[nextState]}“ gesetzt.`
      await loadTasks(false)
    } catch (error) {
      if (!controller.signal.aborted) {
        actionError.value =
          adminFailure(error) === 'denied'
            ? 'Keine Berechtigung für diese Aufgabenänderung.'
            : 'Statusänderung konnte nicht gespeichert werden.'
      }
    } finally {
      if (actionController === controller) {
        actionController = undefined
        busy.value = false
      }
    }
  }

  const assigneeItems = computed(() => {
    const userId = sessionUserId.value
    const items = new Map<string, string>()
    for (const option of assigneeOptions.value) {
      items.set(option.id, option.name)
    }
    const existing = editingTask.value
    if (existing?.assignee_id && !items.has(existing.assignee_id)) {
      items.set(existing.assignee_id, existing.assignee_name || existing.display_name || 'Zugewiesene Person')
    }
    if (userId && !items.has(userId)) {
      items.set(userId, sessionUserLabel.value)
    }
    return [...items.entries()].map(([id, label]) => selectItem(label, id))
  })

  async function loadAssignees() {
    if (assigneesLoaded.value || assigneesLoading.value) return
    assigneeController?.abort()
    const controller = new AbortController()
    assigneeController = controller
    const rpc = makeRpc(undefined, controller.signal)
    if (!rpc) return
    assigneesLoading.value = true
    try {
      const result = await fetchAssignees(rpc)
      if (controller.signal.aborted) return
      assigneeOptions.value = Array.isArray(result) ? result : []
      assigneesLoaded.value = true
    } catch {
      if (!controller.signal.aborted) {
        assigneeOptions.value = []
        assigneesLoaded.value = true
      }
    } finally {
      if (assigneeController === controller) {
        assigneeController = undefined
        assigneesLoading.value = false
      }
    }
  }

  function openCreateDialog() {
    editingTask.value = undefined
    draftTitle.value = ''
    draftDescription.value = ''
    draftState.value = 'open'
    draftScope.value = 'operations'
    draftDueDate.value = ''
    draftAssigneeId.value = sessionUserId.value ?? ''
    actionError.value = ''
    editorOpen.value = true
    void loadAssignees()
  }

  function openEditDialog(row: WorkTaskItem) {
    editingTask.value = row
    draftTitle.value = row.title
    draftDescription.value = row.description
    draftState.value = row.state
    draftScope.value = row.scope
    draftDueDate.value = row.due_at ? row.due_at.slice(0, 10) : ''
    draftAssigneeId.value = row.assignee_id || sessionUserId.value || ''
    actionError.value = ''
    editorOpen.value = true
    void loadAssignees()
  }

  async function submitTask() {
    const userId = sessionUserId.value
    const title = draftTitle.value.trim()
    if (!userId || !title || busy.value) return
    const existing = editingTask.value
    actionController?.abort()
    const controller = new AbortController()
    actionController = controller
    const rpc = makeRpc(undefined, controller.signal)
    if (!rpc) return
    busy.value = true
    notice.value = ''
    actionError.value = ''
    try {
      const dueIso = draftDueDate.value ? `${draftDueDate.value}T17:00:00Z` : null
      await saveWorkTask(rpc, {
        id: existing?.id ?? null,
        expectedVersion: existing?.version ?? 0,
        clientId: existing ? null : safeRandomUuid(),
        payload: {
          title,
          description: draftDescription.value.trim(),
          state: draftState.value,
          due_at: dueIso,
          time_zone:
            existing?.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin',
          scope: draftScope.value,
          assignee_id: draftAssigneeId.value || existing?.assignee_id || userId,
          source_message_id: existing?.source_message_id ?? null,
        },
      })
      if (controller.signal.aborted) return
      invalidateDomainQueries('dashboard', 'workbench', 'tasks')
      editorOpen.value = false
      notice.value = existing ? 'Aufgabe aktualisiert.' : 'Aufgabe angelegt.'
      await loadTasks(false)
    } catch (error) {
      if (!controller.signal.aborted) {
        actionError.value =
          adminFailure(error) === 'denied'
            ? 'Keine Berechtigung zum Speichern dieser Aufgabe.'
            : 'Aufgabe konnte nicht gespeichert werden.'
      }
    } finally {
      if (actionController === controller) {
        actionController = undefined
        busy.value = false
      }
    }
  }

  function exportTasksCsv() {
    const rows = selectedRows.value.length ? selectedRows.value : visibleTasks.value
    if (!rows.length) return
    downloadCsv(
      'luminovia-aufgaben.csv',
      ['Titel', 'Status', 'Bereich', 'Fällig am', 'Zeitzone', 'Beschreibung', 'ID'],
      rows.map((row) => [
        row.title,
        WORK_TASK_STATE_LABELS[row.state],
        row.scope === 'private' ? 'Privat' : 'Betrieb',
        row.due_at ? dateTime(row.due_at, 'de', row.time_zone) : '',
        row.time_zone,
        row.description,
        row.id,
      ]),
    )
  }

  function exportTasksJson() {
    const rows = selectedRows.value.length ? selectedRows.value : visibleTasks.value
    if (!rows.length) return
    saveBlob(
      new Blob([JSON.stringify(rows, null, 2)], { type: 'application/json;charset=utf-8' }),
      'luminovia-aufgaben.json',
    )
  }

  return {
    tasks,
    nextCursor,
    loadingTasks,
    busy,
    taskError,
    notice,
    actionError,
    search,
    stateFilter,
    onlyOverdue,
    selectedIds,
    selectedRows,
    visibleTasks,
    stateCounts,
    overdueCount,
    cancelConfirmTargets,
    editorOpen,
    editingTask,
    draftTitle,
    draftDescription,
    draftState,
    draftScope,
    draftDueDate,
    draftAssigneeId,
    assigneeItems,
    assigneesLoading,
    loadTasks,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    requestTransition,
    executeBulkState,
    openCreateDialog,
    openEditDialog,
    submitTask,
    exportTasksCsv,
    exportTasksJson,
  }
}
