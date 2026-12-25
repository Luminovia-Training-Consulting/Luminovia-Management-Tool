import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { meetingHref } from '~/lib/agenda-command'
import type { CourseAttachment } from '~/lib/course-attachment'
import { uploadOutline } from '~/lib/course-attachment'
import { changedTime, localTime } from '~/lib/course-clock'
import { courseTime } from '~/lib/course-library'
import {
  changeReadiness,
  checkLabels,
  progressLabels,
  readReadiness,
  readinessReceiptSchema,
  readinessTaskInputSchema,
  taskStatus,
  type ReadinessChange,
  type ReadinessTask,
  type ReadinessTaskStatus,
} from '~/lib/course-readiness'
import { courseRpc } from '~/lib/course-request'
import {
  changeClassroom,
  readWorkspace,
  type CourseWorkspace,
  type WorkspaceContext,
} from '~/lib/course-workspace'
import { downloadCsv } from '~/lib/csv-export'
import { downloadCourseDocument } from '~/lib/document-download'
import { invoiceDate } from '~/lib/finance'
import { invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'

export const READINESS_EXAM_LABELS = {
  none: 'Keine Prüfung',
  undecided: 'Noch offen',
  required: 'Erforderlich',
  prepared: 'Vorbereitet',
} as const

const responsibilities = {
  management: 'Verwaltung',
  company: 'Firma',
  lecturer: 'Lehrkraft',
  assignee: 'Zuständige Person',
} as const

const taskStatusMeta: Record<
  ReadinessTaskStatus,
  { label: string; color: 'success' | 'warning' | 'neutral'; variant: 'subtle' | 'outline' }
> = {
  prepared: { label: 'Vorbereitet', color: 'success', variant: 'subtle' },
  open: { label: 'Nicht vorbereitet', color: 'warning', variant: 'subtle' },
  cancelled: { label: 'Abgebrochen', color: 'neutral', variant: 'outline' },
}

const dayKey = (lecturerId: string, day: string) => `${lecturerId}:${day}`

function formatDay(value: string) {
  return /^\d{4}-\d{2}-\d{2}$/.test(value) ? invoiceDate(value) : value
}

export function useReadinessCourse(id: () => string) {
  const config = useRuntimeConfig().public
  const client = usePortal()
  const { session } = usePortalAuth()
  const { capabilities } = useInstallation()
  const actor = computed(() => session.value?.user.id)

  const onlyOpenChecks = ref(false)
  const taskSearch = ref('')
  const taskStateFilter = ref<'all' | ReadinessTaskStatus>('all')
  const mineTasksOnly = ref(false)
  const confirm = ref(false)
  const examMarked = ref(false)
  const workspace = shallowRef<CourseWorkspace | null>(null)
  const companyPlatform = ref(false)
  const meetingUrl = ref('')
  const directMeetingUrl = ref('')
  const accessBusy = ref(false)
  const accessNotice = ref('')
  const accessError = ref('')
  const assignTitle = ref('')
  const assignUser = ref('')
  const assignDue = ref('')
  const assignRequired = ref(false)
  const assignError = ref('')
  const editingTaskId = ref('')
  const editTaskTitle = ref('')
  const editTaskResponsible = ref('')
  const editTaskDue = ref('')
  const editTaskRequired = ref(false)
  const editTaskError = ref('')
  const confirmArchiveTaskId = ref('')
  const taskBulkMode = ref(false)
  const selectedTaskIds = shallowRef<ReadonlySet<string>>(new Set())
  const taskBulkConfirmArchive = ref(false)
  const taskBulkNotice = ref('')
  const taskBulkError = ref('')
  const taskBulkBusy = ref(false)
  const dayBulkBusy = ref(false)
  const dayBulkNotice = ref('')
  const dayBulkError = ref('')
  const pendingDays = shallowRef<ReadonlySet<string>>(new Set())
  const pendingAccess = shallowRef<ReadonlySet<string>>(new Set())
  const pendingTasks = shallowRef<ReadonlySet<string>>(new Set())
  const optimisticDays = shallowRef<ReadonlyMap<string, boolean>>(new Map())
  const optimisticAccess = shallowRef<ReadonlyMap<string, boolean>>(new Map())
  const optimisticTasks = shallowRef<ReadonlyMap<string, ReadinessTaskStatus>>(new Map())
  const rowError = ref('')
  const copiedSummary = ref(false)

  let accessController: AbortController | undefined
  let bulkAbort: AbortController | undefined
  const rowControllers = new Set<AbortController>()

  const {
    value: row,
    status,
    reload,
    save,
    busy,
    notice,
    warning,
    transfer,
    transferError,
  } = useCourseQuery(id, (ctx) => readReadiness(ctx, id()), { cacheKey: 'readiness-detail' })

  function abortRowControllers() {
    for (const ctrl of rowControllers) ctrl.abort()
    rowControllers.clear()
  }

  watch(id, () => {
    bulkAbort?.abort()
    bulkAbort = undefined
    abortRowControllers()
    confirm.value = false
    examMarked.value = false
    assignTitle.value = ''
    assignUser.value = ''
    assignDue.value = ''
    assignRequired.value = false
    assignError.value = ''
    editingTaskId.value = ''
    confirmArchiveTaskId.value = ''
    editTaskError.value = ''
    selectedTaskIds.value = new Set()
    taskBulkConfirmArchive.value = false
    taskBulkNotice.value = ''
    taskBulkError.value = ''
    dayBulkNotice.value = ''
    dayBulkError.value = ''
    pendingDays.value = new Set()
    pendingAccess.value = new Set()
    pendingTasks.value = new Set()
    optimisticDays.value = new Map()
    optimisticAccess.value = new Map()
    optimisticTasks.value = new Map()
    rowError.value = ''
  })

  onScopeDispose(() => {
    accessController?.abort()
    bulkAbort?.abort()
    abortRowControllers()
  })

  function invalidateReadinessCaches() {
    invalidateDomainQueries(
      'course-readiness-batch:',
      'readiness-detail',
      'readiness-overview',
      'course-',
      'dashboard',
    )
  }

  async function copyReadinessSummary() {
    const current = row.value
    if (!current) return
    const openList = current.checks
      .filter((item) => item.applicable && !item.complete)
      .map((item) => `- ${checkLabels[item.code]} (${responsibilities[item.responsible]})`)
    const origin = typeof window !== 'undefined' ? window.location.origin : ''
    const linkHref = origin ? `${origin}/readiness/${current.id}` : `/readiness/${current.id}`
    const summary = [
      `${current.title} (${current.organisation_name ?? 'Freier Kurs'})`,
      `Status: ${progressLabels[current.status]} · ${current.percentage} % (${current.completed_count}/${current.applicable_count})`,
      ...(current.starts_at ? [`Start: ${courseTime(current.starts_at, current.time_zone)}`] : []),
      ...(openList.length ? ['Offene Prüfpunkte:', ...openList] : ['Alle Prüfpunkte erledigt.']),
      `Link: ${linkHref}`,
    ].join('\n')
    try {
      await navigator.clipboard.writeText(summary)
      copiedSummary.value = true
      setTimeout(() => {
        copiedSummary.value = false
      }, 2000)
    } catch {
      copiedSummary.value = false
    }
  }

  watch(
    row,
    (current) => {
      directMeetingUrl.value = current?.settings.meeting_url ?? ''
      if (!current) return
      if (optimisticDays.value.size) {
        const next = new Map(optimisticDays.value)
        for (const key of next.keys()) if (!pendingDays.value.has(key)) next.delete(key)
        optimisticDays.value = next
      }
      if (optimisticAccess.value.size) {
        const next = new Map(optimisticAccess.value)
        for (const key of next.keys()) if (!pendingAccess.value.has(key)) next.delete(key)
        optimisticAccess.value = next
      }
      if (optimisticTasks.value.size) {
        const next = new Map(optimisticTasks.value)
        for (const key of next.keys()) if (!pendingTasks.value.has(key)) next.delete(key)
        optimisticTasks.value = next
      }
    },
    { immediate: true },
  )

  watch(
    [id, () => session.value?.user.id, () => capabilities.value?.lms, () => capabilities.value?.academy],
    async ([runId, userId, lms, academy]) => {
      accessController?.abort()
      accessBusy.value = false
      accessNotice.value = ''
      accessError.value = ''
      workspace.value = null
      if (!runId || !client || !session.value || !userId || !capabilities.value || (!lms && !academy)) {
        return
      }
      const controller = new AbortController()
      accessController = controller
      const ctx: WorkspaceContext = {
        client,
        session: session.value,
        signal: controller.signal,
        run: runId,
        installation: capabilities.value,
        config,
      }
      try {
        const ws = await readWorkspace(ctx)
        if (controller.signal.aborted || !ws) return
        workspace.value = ws
        companyPlatform.value = Boolean(ws.link?.company_platform)
        meetingUrl.value = ws.link?.url ?? ''
      } catch {
        // Optional access-link panel; readiness view remains usable without LMS link metadata.
      }
    },
    { immediate: true },
  )

  const link = computed(() => meetingHref(row.value?.meeting_url ?? ''))
  const isAssignedLecturer = computed(() =>
    Boolean(actor.value && row.value?.lecturers.some((item) => item.id === actor.value)),
  )
  const canEditCompanyAccess = computed(() =>
    Boolean(
      row.value &&
      (row.value.company_preparation || row.value.can_manage) &&
      workspace.value?.lms &&
      workspace.value.writable &&
      workspace.value.link?.can_edit,
    ),
  )
  const canEditDirectMeetingUrl = computed(() =>
    Boolean(row.value && row.value.can_manage && !canEditCompanyAccess.value),
  )
  const showCompanyDeliveryLink = computed(() =>
    Boolean(row.value && !capabilities.value?.lms && row.value.company_preparation),
  )
  const accessTaskExists = computed(() =>
    Boolean(
      row.value?.tasks.some(
        (task) => task.title.toLowerCase().includes('zugang') && taskStatus(task) === 'open',
      ),
    ),
  )
  const canMarkExam = computed(() =>
    Boolean(
      capabilities.value?.lms === true &&
      row.value?.exam_decision &&
      (row.value.exam_decision.state === 'required' ||
        row.value.exam_decision.state === 'undecided' ||
        row.value.exam_decision.state === 'prepared') &&
      ((row.value.can_manage && !row.value.company_preparation) || isAssignedLecturer.value),
    ),
  )

  async function toggleAccessRow(lecturerId: string, prepared: boolean) {
    const current = row.value
    const activeSession = session.value
    if (!current || !client || !activeSession || pendingAccess.value.has(lecturerId)) return
    rowError.value = ''
    const nextPending = new Set(pendingAccess.value)
    nextPending.add(lecturerId)
    pendingAccess.value = nextPending
    const nextOpt = new Map(optimisticAccess.value)
    nextOpt.set(lecturerId, prepared)
    optimisticAccess.value = nextOpt
    const ctrl = new AbortController()
    rowControllers.add(ctrl)
    try {
      await changeReadiness({ client, session: activeSession, signal: ctrl.signal }, current, {
        kind: 'access',
        lecturerId,
        prepared,
      })
      if (ctrl.signal.aborted) return
      invalidateReadinessCaches()
      reload()
    } catch {
      if (!ctrl.signal.aborted) {
        const reverted = new Map(optimisticAccess.value)
        reverted.delete(lecturerId)
        optimisticAccess.value = reverted
        rowError.value = 'Zugangsstatus konnte nicht gespeichert werden. Bitte erneut versuchen.'
      }
    } finally {
      rowControllers.delete(ctrl)
      if (!ctrl.signal.aborted) {
        const done = new Set(pendingAccess.value)
        done.delete(lecturerId)
        pendingAccess.value = done
      }
    }
  }

  async function toggleDayRow(day: string, lecturerId: string, prepared: boolean) {
    const current = row.value
    const activeSession = session.value
    const key = dayKey(lecturerId, day)
    if (!current || !client || !activeSession || pendingDays.value.has(key)) return
    rowError.value = ''
    const nextPending = new Set(pendingDays.value)
    nextPending.add(key)
    pendingDays.value = nextPending
    const nextOpt = new Map(optimisticDays.value)
    nextOpt.set(key, prepared)
    optimisticDays.value = nextOpt
    const ctrl = new AbortController()
    rowControllers.add(ctrl)
    try {
      await changeReadiness({ client, session: activeSession, signal: ctrl.signal }, current, {
        kind: 'day',
        day,
        lecturerId,
        prepared,
      })
      if (ctrl.signal.aborted) return
      invalidateReadinessCaches()
      reload()
    } catch {
      if (!ctrl.signal.aborted) {
        const reverted = new Map(optimisticDays.value)
        reverted.delete(key)
        optimisticDays.value = reverted
        rowError.value = 'Unterrichtstag konnte nicht aktualisiert werden. Bitte erneut versuchen.'
      }
    } finally {
      rowControllers.delete(ctrl)
      if (!ctrl.signal.aborted) {
        const done = new Set(pendingDays.value)
        done.delete(key)
        pendingDays.value = done
      }
    }
  }

  async function toggleTaskRow(taskId: string, nextStatus: ReadinessTaskStatus) {
    const current = row.value
    const activeSession = session.value
    if (!current || !client || !activeSession || pendingTasks.value.has(taskId)) return
    rowError.value = ''
    const nextPending = new Set(pendingTasks.value)
    nextPending.add(taskId)
    pendingTasks.value = nextPending
    const nextOpt = new Map(optimisticTasks.value)
    nextOpt.set(taskId, nextStatus)
    optimisticTasks.value = nextOpt
    const ctrl = new AbortController()
    rowControllers.add(ctrl)
    try {
      await changeReadiness({ client, session: activeSession, signal: ctrl.signal }, current, {
        kind: 'task',
        id: taskId,
        status: nextStatus,
      })
      if (ctrl.signal.aborted) return
      invalidateReadinessCaches()
      reload()
    } catch {
      if (!ctrl.signal.aborted) {
        const reverted = new Map(optimisticTasks.value)
        reverted.delete(taskId)
        optimisticTasks.value = reverted
        rowError.value = 'Aufgabenstatus konnte nicht gespeichert werden. Bitte erneut versuchen.'
      }
    } finally {
      rowControllers.delete(ctrl)
      if (!ctrl.signal.aborted) {
        const done = new Set(pendingTasks.value)
        done.delete(taskId)
        pendingTasks.value = done
      }
    }
  }

  function submitNewTask() {
    assignError.value = ''
    try {
      const dueAt = changedTime(assignDue.value, null)
      const parsed = readinessTaskInputSchema.safeParse({
        title: assignTitle.value.trim(),
        responsible_user_id: assignUser.value,
        required: assignRequired.value,
        archived: false,
        due_at: dueAt,
      })
      if (!parsed.success) {
        assignError.value = 'Bitte Titel und verantwortliche Person prüfen.'
        return
      }
      void save(async (ctx, data) => {
        const result = await changeReadiness(ctx, data, { kind: 'assign', task: parsed.data })
        invalidateReadinessCaches()
        assignTitle.value = ''
        assignUser.value = ''
        assignRequired.value = false
        assignDue.value = ''
        return result
      })
    } catch {
      assignError.value = 'Bitte die Fälligkeit prüfen.'
    }
  }

  function change(action: ReadinessChange) {
    void save(async (ctx, data) => {
      const result = await changeReadiness(ctx, data, action)
      if (action.kind === 'prepareExam') examMarked.value = true
      invalidateReadinessCaches()
      return result
    })
  }

  function saveDirectMeetingUrl() {
    const current = row.value
    if (!current || !current.can_manage) return
    accessError.value = ''
    const trimmed = directMeetingUrl.value.trim()
    if (trimmed && !meetingHref(trimmed)) {
      accessError.value = 'Bitte einen gültigen HTTPS-Link ohne Zugangsdaten eingeben.'
      return
    }
    change({
      kind: 'settings',
      settings: {
        materials_required: current.settings.materials_required,
        customer_required: current.settings.customer_required,
        contact_required: current.settings.contact_required,
        agreement_required: current.settings.agreement_required,
        instructions_required: current.settings.instructions_required,
        instructions: current.settings.instructions,
        meeting_url: trimmed,
        preparation_deadline: current.settings.preparation_deadline,
      },
    })
  }

  function startEditTask(task: ReadinessTask) {
    confirmArchiveTaskId.value = ''
    editingTaskId.value = task.id
    editTaskTitle.value = task.title
    editTaskResponsible.value = task.responsible_user_id
    editTaskDue.value = localTime(task.due_at)
    editTaskRequired.value = task.required
    editTaskError.value = ''
  }

  function cancelEditTask() {
    editingTaskId.value = ''
    editTaskError.value = ''
  }

  function saveEditedTask(task: ReadinessTask) {
    const title = editTaskTitle.value.trim()
    if (!title) {
      editTaskError.value = 'Bitte einen Titel eingeben.'
      return
    }
    let dueAt: string | null
    try {
      dueAt = changedTime(editTaskDue.value, task.due_at)
    } catch {
      editTaskError.value = 'Bitte die Fälligkeit prüfen.'
      return
    }
    editTaskError.value = ''
    const parsed = readinessTaskInputSchema.safeParse({
      title,
      responsible_user_id: editTaskResponsible.value,
      required: editTaskRequired.value,
      due_at: dueAt,
      archived: false,
    })
    if (!parsed.success) {
      editTaskError.value = 'Bitte die Aufgabendaten prüfen.'
      return
    }
    void save(async (ctx, data) => {
      if (!data.can_manage) throw new Error('denied')
      const receipt = readinessReceiptSchema.parse(
        await courseRpc(ctx, 'save_readiness_task', {
          p_course_run_id: data.id,
          p_task_id: task.id,
          p_expected_version: task.version,
          p_request_id: safeRandomUuid(),
          p_payload: parsed.data,
        }),
      )
      editingTaskId.value = ''
      invalidateReadinessCaches()
      return receipt
    })
  }

  function archiveTask(task: ReadinessTask) {
    const parsed = readinessTaskInputSchema.safeParse({
      title: task.title,
      responsible_user_id: task.responsible_user_id,
      required: task.required,
      due_at: task.due_at,
      archived: true,
    })
    if (!parsed.success) return
    void save(async (ctx, data) => {
      if (!data.can_manage) throw new Error('denied')
      const receipt = readinessReceiptSchema.parse(
        await courseRpc(ctx, 'save_readiness_task', {
          p_course_run_id: data.id,
          p_task_id: task.id,
          p_expected_version: task.version,
          p_request_id: safeRandomUuid(),
          p_payload: parsed.data,
        }),
      )
      confirmArchiveTaskId.value = ''
      invalidateReadinessCaches()
      return receipt
    })
  }

  const unpreparedDays = computed(() =>
    (row.value?.prepared_days ?? []).filter(
      (day) => !day.prepared && (actor.value === day.lecturer_id || row.value?.can_manage),
    ),
  )

  async function markAllDaysPrepared() {
    const current = row.value
    const targets = unpreparedDays.value
    if (!current || !client || !session.value || dayBulkBusy.value || !targets.length) return
    bulkAbort?.abort()
    const controller = new AbortController()
    bulkAbort = controller
    dayBulkBusy.value = true
    dayBulkNotice.value = ''
    dayBulkError.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const day of targets) {
        if (controller.signal.aborted) return
        try {
          await changeReadiness({ client, session: session.value, signal: controller.signal }, current, {
            kind: 'day',
            day: day.day,
            lecturerId: day.lecturer_id,
            prepared: true,
          })
          ok++
        } catch {
          if (controller.signal.aborted) return
          failed++
        }
      }
      if (controller.signal.aborted) return
      if (failed === 0) {
        dayBulkNotice.value = `${ok} ${ok === 1 ? 'Tag' : 'Tage'} als vorbereitet markiert.`
      } else {
        dayBulkError.value = `${ok} markiert, ${failed} fehlgeschlagen.`
      }
      if (ok > 0) invalidateReadinessCaches()
      reload()
    } finally {
      if (bulkAbort === controller) {
        bulkAbort = undefined
        dayBulkBusy.value = false
      }
    }
  }

  function exportChecklistCsv() {
    const current = row.value
    if (!current) return
    const csvRows: (string | number | boolean | null | undefined)[][] = []
    for (const check of current.checks) {
      if (!check.applicable) continue
      csvRows.push([
        'Prüfpunkt',
        checkLabels[check.code],
        responsibilities[check.responsible],
        check.complete ? 'Erledigt' : check.blocking ? 'Blockiert' : 'Offen',
        '',
      ])
    }
    for (const day of current.prepared_days ?? []) {
      csvRows.push([
        'Unterrichtstag',
        formatDay(day.day),
        day.display_name,
        day.prepared ? 'Vorbereitet' : 'Offen',
        '',
      ])
    }
    for (const task of current.tasks) {
      csvRows.push([
        'Aufgabe',
        task.title,
        task.responsible_name,
        taskStatusMeta[taskStatus(task)].label,
        task.due_at ? courseTime(task.due_at, current.time_zone) : '',
      ])
    }
    downloadCsv(
      `luminovia-checkliste-${current.id.slice(0, 8)}.csv`,
      ['Bereich', 'Eintrag', 'Verantwortlich', 'Status', 'Fälligkeit'],
      csvRows,
    )
  }

  const visibleChecks = computed(() => {
    const list = (row.value?.checks ?? []).filter((item) => item.applicable)
    return onlyOpenChecks.value ? list.filter((item) => !item.complete) : list
  })
  const filteredTasks = computed(() => {
    const list = row.value?.tasks ?? []
    const term = taskSearch.value.trim().toLocaleLowerCase('de')
    return list.filter((task) => {
      if (mineTasksOnly.value && task.responsible_user_id !== actor.value) return false
      if (taskStateFilter.value !== 'all' && taskStatus(task) !== taskStateFilter.value) return false
      if (!term) return true
      return (
        task.title.toLocaleLowerCase('de').includes(term) ||
        task.responsible_name.toLocaleLowerCase('de').includes(term)
      )
    })
  })
  const selectableTasks = computed(() =>
    filteredTasks.value.filter((task) => task.can_complete || row.value?.can_manage),
  )
  const selectedTasks = computed(() =>
    (row.value?.tasks ?? []).filter((task) => selectedTaskIds.value.has(task.id)),
  )
  const bulkOpenTasks = computed(() =>
    selectedTasks.value.filter((task) => task.can_complete && taskStatus(task) !== 'prepared'),
  )
  const bulkDoneTasks = computed(() =>
    selectedTasks.value.filter((task) => task.can_complete && taskStatus(task) !== 'open'),
  )
  const bulkCancellableTasks = computed(() =>
    selectedTasks.value.filter((task) => task.can_complete && taskStatus(task) !== 'cancelled'),
  )
  const bulkArchivableTasks = computed(() => (row.value?.can_manage ? selectedTasks.value : []))

  watch(taskBulkMode, (enabled) => {
    if (!enabled) {
      selectedTaskIds.value = new Set()
      taskBulkConfirmArchive.value = false
    }
  })

  function setTaskSelected(taskId: string, selected: boolean) {
    const next = new Set(selectedTaskIds.value)
    if (selected) next.add(taskId)
    else next.delete(taskId)
    selectedTaskIds.value = next
    taskBulkConfirmArchive.value = false
  }

  function selectAllTasks() {
    selectedTaskIds.value = new Set(selectableTasks.value.map((task) => task.id))
    taskBulkConfirmArchive.value = false
  }

  function clearTaskSelection() {
    selectedTaskIds.value = new Set()
    taskBulkConfirmArchive.value = false
  }

  function resetTaskFilters() {
    taskSearch.value = ''
    taskStateFilter.value = 'all'
    mineTasksOnly.value = false
  }

  async function bulkSetTaskStatus(nextStatus: ReadinessTaskStatus) {
    const current = row.value
    const targets =
      nextStatus === 'prepared'
        ? bulkOpenTasks.value
        : nextStatus === 'open'
          ? bulkDoneTasks.value
          : bulkCancellableTasks.value
    if (!current || !client || !session.value || taskBulkBusy.value || !targets.length) return
    bulkAbort?.abort()
    const controller = new AbortController()
    bulkAbort = controller
    taskBulkBusy.value = true
    taskBulkNotice.value = ''
    taskBulkError.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const task of targets) {
        if (controller.signal.aborted) return
        try {
          readinessReceiptSchema.parse(
            await courseRpc(
              { client, session: session.value, signal: controller.signal },
              'complete_readiness_task',
              {
                p_task_id: task.id,
                p_completed: nextStatus === 'prepared',
                p_status: nextStatus,
                p_expected_version: task.version,
                p_request_id: safeRandomUuid(),
              },
            ),
          )
          ok++
        } catch {
          if (controller.signal.aborted) return
          failed++
        }
      }
      if (controller.signal.aborted) return
      selectedTaskIds.value = new Set()
      if (failed === 0) {
        taskBulkNotice.value = `${ok} Aufgaben auf „${taskStatusMeta[nextStatus].label}“ gesetzt.`
        taskBulkMode.value = false
      } else {
        taskBulkError.value = `${ok} aktualisiert, ${failed} fehlgeschlagen.`
      }
      if (ok > 0) invalidateReadinessCaches()
      reload()
    } finally {
      if (bulkAbort === controller) {
        bulkAbort = undefined
        taskBulkBusy.value = false
      }
    }
  }

  async function bulkArchiveTasks() {
    const current = row.value
    const targets = bulkArchivableTasks.value
    if (
      !current ||
      !current.can_manage ||
      !client ||
      !session.value ||
      taskBulkBusy.value ||
      !targets.length
    ) {
      return
    }
    bulkAbort?.abort()
    const controller = new AbortController()
    bulkAbort = controller
    taskBulkBusy.value = true
    taskBulkNotice.value = ''
    taskBulkError.value = ''
    let ok = 0
    let failed = 0
    try {
      for (const task of targets) {
        if (controller.signal.aborted) return
        const parsed = readinessTaskInputSchema.safeParse({
          title: task.title,
          responsible_user_id: task.responsible_user_id,
          required: task.required,
          due_at: task.due_at,
          archived: true,
        })
        if (!parsed.success) {
          failed++
          continue
        }
        try {
          readinessReceiptSchema.parse(
            await courseRpc(
              { client, session: session.value, signal: controller.signal },
              'save_readiness_task',
              {
                p_course_run_id: current.id,
                p_task_id: task.id,
                p_expected_version: task.version,
                p_request_id: safeRandomUuid(),
                p_payload: parsed.data,
              },
            ),
          )
          ok++
        } catch {
          if (controller.signal.aborted) return
          failed++
        }
      }
      if (controller.signal.aborted) return
      selectedTaskIds.value = new Set()
      taskBulkConfirmArchive.value = false
      if (failed === 0) {
        taskBulkNotice.value = `${ok} Aufgaben archiviert.`
        taskBulkMode.value = false
      } else {
        taskBulkError.value = `${ok} archiviert, ${failed} fehlgeschlagen.`
      }
      if (ok > 0) invalidateReadinessCaches()
      reload()
    } finally {
      if (bulkAbort === controller) {
        bulkAbort = undefined
        taskBulkBusy.value = false
      }
    }
  }

  async function savePlatformAccess() {
    const current = row.value
    const ws = workspace.value
    const activeSession = session.value
    if (!current || !ws || !client || !activeSession || accessBusy.value) return
    accessError.value = ''
    accessNotice.value = ''
    const trimmedUrl = meetingUrl.value.trim()
    if (!companyPlatform.value && trimmedUrl && !meetingHref(trimmedUrl)) {
      accessError.value = 'Bitte einen gültigen HTTPS-Link ohne Zugangsdaten eingeben.'
      return
    }
    const nextCompany = companyPlatform.value
    const nextUrl = nextCompany ? null : trimmedUrl || null
    accessBusy.value = true
    const controller = new AbortController()
    accessController?.abort()
    accessController = controller
    const wsCtx: WorkspaceContext = {
      client,
      session: activeSession,
      signal: controller.signal,
      run: current.id,
      installation: capabilities.value ?? undefined,
      config,
    }
    try {
      await changeClassroom(wsCtx, ws, {
        kind: 'meeting',
        company: nextCompany,
        url: nextUrl ?? '',
      })
      if (controller.signal.aborted || accessController !== controller) return
      // Advance workspace.link immediately so a subsequent save never sends a stale p_expected_version.
      if (ws.link && ws.link.version !== undefined) {
        const changed = nextUrl !== ws.link.url || nextCompany !== !!ws.link.company_platform
        workspace.value = {
          ...ws,
          link: {
            ...ws.link,
            url: nextUrl,
            company_platform: nextCompany,
            version: ws.link.version + (changed ? 1 : 0),
          },
        }
      }
      invalidateReadinessCaches()
      accessNotice.value = 'Zugangseinstellung gespeichert.'
      reload()
      const latestSession = session.value
      if (latestSession) {
        try {
          const refreshed = await readWorkspace({ ...wsCtx, session: latestSession })
          if (!controller.signal.aborted && accessController === controller && refreshed) {
            workspace.value = refreshed
            companyPlatform.value = Boolean(refreshed.link?.company_platform)
            meetingUrl.value = refreshed.link?.url ?? ''
          }
        } catch {
          // Keep the verified local version increment when the follow-up workspace read fails.
        }
      }
    } catch {
      if (!controller.signal.aborted && accessController === controller) {
        accessError.value = 'Zugangseinstellung konnte nicht gespeichert werden. Bitte erneut laden.'
      }
    } finally {
      if (accessController === controller) {
        accessController = undefined
        accessBusy.value = false
      }
    }
  }

  function createAccessTask() {
    const current = row.value
    if (!current || !current.can_manage || !actor.value) return
    change({
      kind: 'assign',
      task: {
        title: 'Dozent hat Zugang (z. B. MS Teams / Firmenportal)',
        responsible_user_id: actor.value,
        required: true,
        archived: false,
        due_at: current.effective_deadline ?? null,
      },
    })
  }

  function outline(lecturer: string) {
    void transfer(async (ctx, course) => {
      const document = course.teaching_outlines?.find((plan) => plan.lecturer_id === lecturer)?.document
      if (!document) throw new Error('denied')
      await downloadCourseDocument({
        ...ctx,
        config,
        name: document.name,
        courseDocument: { kind: 'teaching_outline', id: course.id, version_id: document.version_id },
      })
    })
  }

  function upload(entry: CourseAttachment) {
    void transfer(async (ctx, course) => {
      await uploadOutline({ ...ctx, config }, course, entry)
      if (!ctx.signal.aborted) reload()
    })
  }

  return {
    actor,
    row,
    status,
    reload,
    busy,
    notice,
    warning,
    transferError,
    rowError,
    onlyOpenChecks,
    visibleChecks,
    link,
    copiedSummary,
    copyReadinessSummary,
    exportChecklistCsv,
    canEditCompanyAccess,
    canEditDirectMeetingUrl,
    showCompanyDeliveryLink,
    accessTaskExists,
    companyPlatform,
    meetingUrl,
    directMeetingUrl,
    accessBusy,
    accessNotice,
    accessError,
    savePlatformAccess,
    saveDirectMeetingUrl,
    createAccessTask,
    canMarkExam,
    confirm,
    examMarked,
    unpreparedDays,
    dayBulkBusy,
    dayBulkNotice,
    dayBulkError,
    markAllDaysPrepared,
    pendingDays,
    pendingAccess,
    pendingTasks,
    optimisticDays,
    optimisticAccess,
    optimisticTasks,
    toggleAccessRow,
    toggleDayRow,
    toggleTaskRow,
    outline,
    upload,
    change,
    taskSearch,
    taskStateFilter,
    mineTasksOnly,
    filteredTasks,
    selectableTasks,
    selectedTaskIds,
    taskBulkMode,
    taskBulkConfirmArchive,
    taskBulkNotice,
    taskBulkError,
    taskBulkBusy,
    bulkOpenTasks,
    bulkDoneTasks,
    bulkCancellableTasks,
    bulkArchivableTasks,
    setTaskSelected,
    selectAllTasks,
    clearTaskSelection,
    resetTaskFilters,
    bulkSetTaskStatus,
    bulkArchiveTasks,
    assignTitle,
    assignUser,
    assignDue,
    assignRequired,
    assignError,
    submitNewTask,
    editingTaskId,
    editTaskTitle,
    editTaskResponsible,
    editTaskDue,
    editTaskRequired,
    editTaskError,
    confirmArchiveTaskId,
    startEditTask,
    cancelEditTask,
    saveEditedTask,
    archiveTask,
  }
}
