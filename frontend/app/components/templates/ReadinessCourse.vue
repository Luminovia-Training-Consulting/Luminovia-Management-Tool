<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { downloadCourseDocument } from '~/lib/document-download'
import { uploadOutline, type CourseAttachment } from '~/lib/course-attachment'
import CourseAttachmentPicker from '~/components/molecules/CourseAttachmentPicker.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  readReadiness,
  changeReadiness,
  progressLabels,
  checkLabels,
  readinessReceiptSchema,
  readinessTaskInputSchema,
  taskStatus,
  type ReadinessChange,
  type ReadinessTask,
  type ReadinessTaskStatus,
} from '~/lib/course-readiness'
import { courseRpc } from '~/lib/course-request'
import { changedTime, localTime } from '~/lib/course-clock'
import {
  changeClassroom,
  readWorkspace,
  type CourseWorkspace,
  type WorkspaceContext,
} from '~/lib/course-workspace'
import { meetingHref } from '~/lib/agenda-command'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { invoiceDate } from '~/lib/finance'
import { invalidateDomainQueries } from '~/lib/query-client'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const ReadinessSettings = defineAsyncComponent(() => import('~/components/organisms/ReadinessSettings.vue'))
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { featureAccent } from '~/lib/feature-accents'
import {
  CalendarDays,
  Check,
  CheckCircle2,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  RefreshCw,
} from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'

const props = defineProps<{ id: string }>()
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
} = useCourseQuery(
  () => props.id,
  (ctx) => readReadiness(ctx, props.id),
  { cacheKey: 'readiness-detail' },
)

function abortRowControllers() {
  for (const ctrl of rowControllers) ctrl.abort()
  rowControllers.clear()
}

watch(
  () => props.id,
  () => {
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
  },
)

onScopeDispose(() => {
  accessController?.abort()
  bulkAbort?.abort()
  abortRowControllers()
})

function invalidateReadinessCaches() {
  invalidateDomainQueries(
    'course-readiness-batch:',
    'readiness-detail:',
    'readiness-overview:',
    'course-',
    'dashboard',
  )
}

const copiedSummary = ref(false)
async function copyReadinessSummary() {
  const current = row.value
  if (!current) return
  const openList = current.checks
    .filter((item) => item.applicable && !item.complete)
    .map((item) => `- ${checkLabels[item.code]} (${responsibilities[item.responsible]})`)
  const origin = typeof window !== 'undefined' ? window.location.origin : ''
  const link = origin ? `${origin}/readiness/${current.id}` : `/readiness/${current.id}`
  const summary = [
    `${current.title} (${current.organisation_name ?? 'Freier Kurs'})`,
    `Status: ${progressLabels[current.status]} · ${current.percentage} % (${current.completed_count}/${current.applicable_count})`,
    ...(current.starts_at ? [`Start: ${courseTime(current.starts_at, current.time_zone)}`] : []),
    ...(openList.length ? ['Offene Prüfpunkte:', ...openList] : ['Alle Prüfpunkte erledigt.']),
    `Link: ${link}`,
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
  [
    () => props.id,
    () => session.value?.user.id,
    () => capabilities.value?.lms,
    () => capabilities.value?.academy,
  ],
  async ([runId, userId, lms, academy]) => {
    accessController?.abort()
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

const dayKey = (lecturerId: string, day: string) => `${lecturerId}:${day}`
const isAccessPrepared = (access: { id: string; prepared: boolean }) =>
  optimisticAccess.value.get(access.id) ?? access.prepared
const isDayPrepared = (day: { lecturer_id: string; day: string; prepared: boolean }) =>
  optimisticDays.value.get(dayKey(day.lecturer_id, day.day)) ?? day.prepared
const effectiveTaskStatus = (task: ReadinessTask): ReadinessTaskStatus =>
  optimisticTasks.value.get(task.id) ?? taskStatus(task)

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
        p_request_id: crypto.randomUUID(),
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
        p_request_id: crypto.randomUUID(),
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
const taskStatusOptions: { value: ReadinessTaskStatus; label: string }[] = [
  { value: 'prepared', label: 'Vorbereitet' },
  { value: 'open', label: 'Nicht vorbereitet' },
  { value: 'cancelled', label: 'Abgebrochen' },
]
const taskStatusMeta: Record<
  ReadinessTaskStatus,
  { label: string; variant: 'success' | 'warning' | 'outline' }
> = {
  prepared: { label: 'Vorbereitet', variant: 'success' },
  open: { label: 'Nicht vorbereitet', variant: 'warning' },
  cancelled: { label: 'Abgebrochen', variant: 'outline' },
}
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
function toggleTaskSelect(id: string) {
  const next = new Set(selectedTaskIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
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
              p_request_id: crypto.randomUUID(),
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
  if (!current || !current.can_manage || !client || !session.value || taskBulkBusy.value || !targets.length) {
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
              p_request_id: crypto.randomUUID(),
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

function onMarkExam(checked: boolean) {
  if (checked && row.value?.exam_decision?.state !== 'prepared' && !examMarked.value)
    change({ kind: 'prepareExam' })
}

async function savePlatformAccess() {
  const current = row.value
  const ws = workspace.value
  if (!current || !ws || !client || !session.value || accessBusy.value) return
  accessError.value = ''
  accessNotice.value = ''
  if (!companyPlatform.value && meetingUrl.value.trim() && !meetingHref(meetingUrl.value.trim())) {
    accessError.value = 'Bitte einen gültigen HTTPS-Link ohne Zugangsdaten eingeben.'
    return
  }
  accessBusy.value = true
  const controller = new AbortController()
  accessController?.abort()
  accessController = controller
  try {
    await changeClassroom(
      {
        client,
        session: session.value,
        signal: controller.signal,
        run: current.id,
        installation: capabilities.value ?? undefined,
        config,
      },
      ws,
      {
        kind: 'meeting',
        company: companyPlatform.value,
        url: companyPlatform.value ? '' : meetingUrl.value.trim(),
      },
    )
    if (controller.signal.aborted) return
    invalidateReadinessCaches()
    accessNotice.value = 'Zugangseinstellung gespeichert.'
    reload()
  } catch {
    if (!controller.signal.aborted) {
      accessError.value = 'Zugangseinstellung konnte nicht gespeichert werden. Bitte erneut laden.'
    }
  } finally {
    if (!controller.signal.aborted) accessBusy.value = false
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
const examLabels = {
  none: 'Keine Prüfung',
  undecided: 'Noch offen',
  required: 'Erforderlich',
  prepared: 'Vorbereitet',
}
const responsibilities = {
  management: 'Verwaltung',
  company: 'Firma',
  lecturer: 'Lehrkraft',
  assignee: 'Zuständige Person',
}
function statusVariant(state: string) {
  if (state === 'ready' || state === 'completed') return 'success'
  if (state === 'blocked') return 'destructive'
  return 'warning'
}
function ringStroke(state: string) {
  if (state === 'ready' || state === 'completed') return 'stroke-success'
  if (state === 'blocked') return 'stroke-danger'
  return 'stroke-calendar-yellow'
}
function formatDay(value: string) {
  return /^\d{4}-\d{2}-\d{2}$/.test(value) ? invoiceDate(value) : value
}
</script>
<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <Alert v-if="rowError" tone="destructive" role="alert">{{ rowError }}</Alert>
  <AsyncState v-if="!row" :state="status" @retry="reload" />
  <div v-else class="grid min-w-0 gap-4 wrap-anywhere text-sm">
    <Card :accent="featureAccent(row.id).tone" class="grid min-w-0 gap-4 rounded-2xl">
      <header class="space-y-1.5">
        <p class="text-muted-foreground">{{ row.organisation_name ?? 'Freier Kurs' }}</p>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display text-2xl leading-tight font-bold tracking-tight">{{ row.title }}</h3>
          <Badge :variant="statusVariant(row.status)" class="tabular-nums font-semibold">
            {{ progressLabels[row.status] }} · {{ row.percentage }} %
          </Badge>
        </div>
        <p v-if="row.starts_at" class="text-muted-foreground tabular-nums">
          {{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }} ·
          {{ row.delivery_type === 'online' ? 'Online' : row.venue }}
        </p>
      </header>
      <div class="flex items-center gap-4">
        <ProgressRing
          size="lg"
          :value="row.percentage"
          label="Vorbereitungsfortschritt"
          :stroke-class="ringStroke(row.status)"
        />
        <p class="font-medium tabular-nums">
          {{ row.completed_count }} von {{ row.applicable_count }} erledigt
        </p>
      </div>
      <p v-if="row.effective_deadline" class="text-muted-foreground tabular-nums">
        Vorbereiten bis {{ courseTime(row.effective_deadline, row.time_zone) }}
      </p>
      <nav class="flex flex-wrap gap-2" aria-label="Kursaktionen">
        <Button as-child variant="tinted" shape="pill"
          ><NuxtLink :to="{ path: '/courses', query: { run: id, view: 'course', section: 'dates' } }"
            ><CalendarDays aria-hidden="true" />Termine prüfen</NuxtLink
          ></Button
        >
        <Button as-child variant="accent" shape="pill"
          ><NuxtLink :to="{ path: '/courses', query: { run: id, view: 'course', section: 'materials' } }"
            ><FolderOpen aria-hidden="true" />Materialien</NuxtLink
          ></Button
        >
        <Button v-if="link" as-child shape="pill"
          ><a :href="link" target="_blank" rel="noopener noreferrer"
            ><ExternalLink aria-hidden="true" />Online-Zugang öffnen</a
          ></Button
        >
        <Button type="button" variant="outline" shape="pill" @click="exportChecklistCsv">
          <Download aria-hidden="true" />
          Checkliste CSV
        </Button>
        <Button type="button" variant="outline" shape="pill" @click="copyReadinessSummary">
          <Check v-if="copiedSummary" aria-hidden="true" />
          <Copy v-else aria-hidden="true" />
          {{ copiedSummary ? 'Kopiert' : 'Zusammenfassung kopieren' }}
        </Button>
      </nav>
      <div
        v-if="row.checks.some((item) => item.applicable)"
        class="flex items-center justify-end border-t border-hairline/80 pt-3"
      >
        <Checkbox v-model="onlyOpenChecks" class="min-h-8 text-xs">Nur offene Prüfpunkte</Checkbox>
      </div>
      <div
        v-if="row.checks.some((item) => item.applicable) && !visibleChecks.length"
        class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3 text-muted-foreground"
      >
        <p>Keine offenen Prüfpunkte – alle Anforderungen sind erfüllt.</p>
        <Button
          v-if="onlyOpenChecks"
          type="button"
          variant="ghost"
          size="sm"
          shape="pill"
          @click="onlyOpenChecks = false"
        >
          Alle anzeigen
        </Button>
      </div>
      <div
        v-for="check in visibleChecks"
        :key="check.code"
        class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3"
      >
        <p>{{ checkLabels[check.code] }} · {{ responsibilities[check.responsible] }}</p>
        <div class="flex flex-wrap items-center gap-2">
          <Button v-if="check.href" variant="link" size="sm" as-child>
            <NuxtLink :to="check.href">Öffnen</NuxtLink>
          </Button>
          <Badge :variant="check.complete ? 'success' : check.blocking ? 'destructive' : 'warning'">
            {{ check.complete ? 'Erledigt' : check.blocking ? 'Blockiert' : 'Offen' }}
          </Badge>
          <Button
            v-if="
              check.code === 'sessions' &&
              !check.complete &&
              row.can_manage &&
              !row.company_preparation &&
              row.staffed &&
              row.starts_at
            "
            variant="tinted"
            size="sm"
            shape="pill"
            :disabled="busy || !!warning"
            @click="change({ kind: 'sessions' })"
            ><CheckCircle2 aria-hidden="true" />Termine bestätigen</Button
          >
        </div>
      </div>
      <ReadinessSettings v-if="row.can_manage" :course="row" :disabled="busy || !!warning" @change="change" />
    </Card>
    <Card
      v-if="
        canEditCompanyAccess ||
        canEditDirectMeetingUrl ||
        showCompanyDeliveryLink ||
        (row.can_manage && !accessTaskExists)
      "
      accent="mint"
      class="grid gap-3 rounded-2xl"
    >
      <div class="space-y-1">
        <h3 class="font-display text-base font-bold tracking-tight">
          Zugang für Lehrkraft (Unternehmen &amp; Management)
        </h3>
        <p class="text-xs text-muted-foreground">
          Markiere, ob die Lehrkraft bereits Zugang zur Firmenplattform bzw. zu benötigten Konten (z. B. MS
          Teams, Kundenportal) hat, oder hinterlege den Kurslink.
        </p>
      </div>
      <template v-if="canEditCompanyAccess">
        <Checkbox v-model="companyPlatform" :disabled="accessBusy">
          Zugang über Firmenplattform / eigenes Portal (z. B. MS Teams, Kundenkonto — Dozent hat Zugang)
        </Checkbox>
        <FieldLabel v-if="!companyPlatform" label="Meeting- oder Kurslink (HTTPS)">
          <Input
            v-model="meetingUrl"
            type="url"
            maxlength="2000"
            placeholder="https://..."
            :disabled="accessBusy"
          />
        </FieldLabel>
        <Alert v-if="accessError" tone="destructive">{{ accessError }}</Alert>
        <Alert v-if="accessNotice" tone="success">{{ accessNotice }}</Alert>
        <Button shape="pill" class="justify-self-start" :disabled="accessBusy" @click="savePlatformAccess">
          {{ accessBusy ? 'Wird gespeichert …' : 'Zugang speichern' }}
        </Button>
      </template>
      <template v-else-if="canEditDirectMeetingUrl">
        <FieldLabel label="Abweichender Meeting- oder Kurslink (HTTPS)">
          <Input
            v-model="directMeetingUrl"
            type="url"
            maxlength="2000"
            placeholder="https://..."
            :disabled="busy || !!warning"
          />
        </FieldLabel>
        <Alert v-if="accessError" tone="destructive">{{ accessError }}</Alert>
        <Button
          shape="pill"
          class="justify-self-start"
          :disabled="busy || !!warning"
          @click="saveDirectMeetingUrl"
        >
          Meeting-Link speichern
        </Button>
      </template>
      <Button
        v-if="showCompanyDeliveryLink"
        variant="outline"
        size="sm"
        shape="pill"
        class="justify-self-start"
        as-child
      >
        <NuxtLink :to="{ path: '/courses', query: { run: id, view: 'course', section: 'delivery' } }">
          <ExternalLink aria-hidden="true" />Ort &amp; Zugang einrichten
        </NuxtLink>
      </Button>
      <Button
        v-if="row.can_manage && !accessTaskExists"
        variant="accent"
        shape="pill"
        class="justify-self-start"
        :disabled="busy || !!warning"
        @click="createAccessTask"
      >
        Aufgabe anlegen: Dozenten-Zugang (Teams / Portal)
      </Button>
    </Card>
    <Card v-if="row.settings.instructions" accent="lilac" class="grid gap-3 rounded-2xl"
      ><h3 class="font-display text-base font-bold tracking-tight">
        Hinweise · Version {{ row.settings.instruction_version }}
      </h3>
      <p class="whitespace-pre-wrap">{{ row.settings.instructions }}</p>
      <template v-if="row.can_acknowledge && row.lecturers.some((item) => item.id === actor)">
        <Button
          v-if="row.lecturers.some((item) => item.id === actor && !item.acknowledged)"
          shape="pill"
          class="justify-self-start"
          :disabled="busy || !!warning"
          @click="change({ kind: 'instructions', confirmed: true })"
          ><CheckCircle2 aria-hidden="true" />Hinweise gelesen</Button
        >
        <Button
          v-else
          variant="outline"
          size="sm"
          shape="pill"
          class="justify-self-start"
          :disabled="busy || !!warning"
          @click="change({ kind: 'instructions', confirmed: false })"
          >Bestätigung zurücknehmen</Button
        >
      </template></Card
    >
    <Card v-if="row.lecturers.length" accent="pink" class="grid gap-3 rounded-2xl">
      <h3 class="font-display text-base font-bold tracking-tight">Zugewiesene Lehrkräfte</h3>
      <div
        v-for="(lecturer, idx) in row.lecturers"
        :key="lecturer.id"
        class="flex flex-wrap items-center justify-between gap-2"
        :class="idx > 0 && 'border-t border-hairline/80 pt-3'"
      >
        <div class="flex flex-wrap items-center gap-2">
          <p class="font-medium">{{ lecturer.display_name }}</p>
          <Badge :variant="lecturer.acknowledged ? 'success' : 'warning'">
            {{ lecturer.acknowledged ? 'Hinweise bestätigt' : 'Ausstehend' }}
          </Badge>
        </div>
        <LecturerDirectLinks v-if="lecturer.id !== actor" :lecturer-id="lecturer.id" />
      </div>
    </Card>
    <Card
      v-if="
        row.access_checks?.length ||
        row.prepared_days?.length ||
        row.exam_decision ||
        row.teaching_outlines?.length
      "
      accent="yellow"
      class="grid gap-3 rounded-2xl"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-base font-bold tracking-tight">Unterricht vorbereiten</h3>
        <Button
          v-if="unpreparedDays.length > 0"
          type="button"
          variant="tinted"
          size="sm"
          shape="pill"
          :disabled="busy || dayBulkBusy || !!warning"
          @click="markAllDaysPrepared"
        >
          <CheckCircle2 aria-hidden="true" />
          {{ dayBulkBusy ? 'Wird gespeichert …' : 'Alle Tage vorbereitet' }}
        </Button>
      </div>
      <Alert v-if="dayBulkNotice" tone="success">{{ dayBulkNotice }}</Alert>
      <Alert v-if="dayBulkError" tone="warning">{{ dayBulkError }}</Alert>
      <div
        v-for="(access, idx) in row.access_checks"
        :key="access.id"
        class="flex flex-wrap items-center justify-between gap-2"
        :class="idx > 0 && 'border-t border-hairline/80 pt-2'"
      >
        <Checkbox
          v-if="(actor === access.id || row.can_manage) && access.access_key"
          :model-value="isAccessPrepared(access)"
          :disabled="pendingAccess.has(access.id) || !!warning"
          @update:model-value="(checked) => void toggleAccessRow(access.id, Boolean(checked))"
        >
          {{ access.display_name }} · Zugang geprüft &amp; vorhanden (z. B. Teams / Portal / Link)
        </Checkbox>
        <p v-else>{{ access.display_name }} · Zugang</p>
        <Badge :variant="isAccessPrepared(access) ? 'success' : 'warning'">
          {{
            pendingAccess.has(access.id)
              ? 'Speichert …'
              : isAccessPrepared(access)
                ? 'Zugang geprüft'
                : 'Zugang offen'
          }}
        </Badge>
      </div>
      <div
        v-for="day in row.prepared_days"
        :key="day.lecturer_id + day.day"
        class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-2"
      >
        <Checkbox
          v-if="actor === day.lecturer_id || row.can_manage"
          :model-value="isDayPrepared(day)"
          :disabled="pendingDays.has(dayKey(day.lecturer_id, day.day)) || dayBulkBusy || !!warning"
          @update:model-value="(checked) => void toggleDayRow(day.day, day.lecturer_id, Boolean(checked))"
        >
          {{ day.display_name }} · {{ formatDay(day.day) }} vorbereitet
        </Checkbox>
        <p v-else class="tabular-nums">{{ day.display_name }} · {{ formatDay(day.day) }}</p>
        <Badge :variant="isDayPrepared(day) ? 'success' : 'warning'">
          {{
            pendingDays.has(dayKey(day.lecturer_id, day.day))
              ? 'Speichert …'
              : isDayPrepared(day)
                ? 'Vorbereitet'
                : 'Offen'
          }}
        </Badge>
      </div>
      <div
        v-for="plan in row.teaching_outlines"
        :key="plan.lecturer_id"
        class="grid min-w-0 gap-2 border-t border-hairline/80 pt-3"
      >
        <p>Unterrichtsplan · {{ plan.display_name }} · {{ plan.document?.name ?? 'Offen' }}</p>
        <Button
          v-if="plan.document"
          variant="tinted"
          size="sm"
          shape="pill"
          class="justify-self-start"
          :disabled="busy"
          @click="outline(plan.lecturer_id)"
          ><Download aria-hidden="true" />Unterrichtsplan herunterladen</Button
        >
        <CourseAttachmentPicker
          v-if="plan.lecturer_id === actor && plan.can_upload"
          :disabled="busy || !!warning"
          label="Unterrichtsplan hochladen"
          @upload="upload"
        />
      </div>
      <Alert v-if="transferError" tone="destructive">{{ transferError }}</Alert>
      <div v-if="row.exam_decision" class="grid gap-2 border-t border-hairline/80 pt-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <p class="font-medium">Prüfung / Klausur</p>
          <Badge
            :variant="
              row.exam_decision.state === 'prepared' || row.exam_decision.state === 'none'
                ? 'success'
                : 'warning'
            "
          >
            {{ examLabels[row.exam_decision.state] }}
          </Badge>
        </div>
        <Checkbox
          v-if="canMarkExam"
          :model-value="row.exam_decision.state === 'prepared' || examMarked"
          :disabled="busy || !!warning || row.exam_decision.state === 'prepared' || examMarked"
          @update:model-value="onMarkExam"
        >
          Klausur erstellt / Prüfung vorbereitet
        </Checkbox>
        <p v-if="examMarked && row.exam_decision.state !== 'prepared'" class="text-xs text-muted-foreground">
          Vorbereitung vermerkt. Falls eine schriftliche/zeitgesteuerte Klausur erforderlich ist, lege sie
          zusätzlich
          <NuxtLink :to="{ path: '/lms', query: { run: id } }" class="underline">im Kursraum</NuxtLink> ab.
        </p>
        <template v-if="row.exam_decision.can_confirm_none">
          <Button
            v-if="!confirm"
            variant="outline"
            size="sm"
            shape="pill"
            class="justify-self-start"
            :disabled="busy || !!warning"
            @click="confirm = true"
            >Keine Prüfung vorgesehen</Button
          >
          <div v-else class="flex flex-wrap gap-2">
            <Button size="sm" shape="pill" :disabled="busy || !!warning" @click="change({ kind: 'noExam' })"
              >Ohne Prüfung bestätigen</Button
            >
            <Button variant="outline" size="sm" shape="pill" @click="confirm = false">Abbrechen</Button>
          </div>
        </template>
      </div>
    </Card>
    <Card v-if="row.tasks.length || row.can_manage" accent="peach" class="grid gap-3 rounded-2xl">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-base font-bold tracking-tight">Aufgaben</h3>
        <Button
          v-if="selectableTasks.length"
          type="button"
          :variant="taskBulkMode ? 'brand' : 'outline'"
          size="sm"
          shape="pill"
          :disabled="busy || taskBulkBusy || !!warning"
          :aria-pressed="taskBulkMode"
          @click="taskBulkMode = !taskBulkMode"
        >
          Mehrfachauswahl
        </Button>
      </div>
      <Disclosure
        v-if="row.can_manage && row.responsible_people.length"
        trigger-class="font-semibold"
        label="Aufgabe zuweisen"
      >
        <form class="mt-1 grid min-w-0 gap-3" @submit.prevent="submitNewTask">
          <div class="flex flex-wrap gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy || !!warning"
              @click="
                () => {
                  assignTitle = 'Dozent hat Zugang (z. B. MS Teams / Firmenportal)'
                  assignRequired = true
                }
              "
              >Vorlage: Dozent hat Zugang (Teams / Portal)</Button
            >
          </div>
          <label class="grid gap-1 text-sm font-medium"
            >Aufgabe<Input v-model="assignTitle" required maxlength="500" :disabled="busy || !!warning"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Verantwortlich<Select v-model="assignUser" required :disabled="busy || !!warning"
              ><option value="">Bitte wählen</option>
              <option v-for="person in row.responsible_people" :key="person.id" :value="person.id">
                {{ person.display_name }}
              </option></Select
            ></label
          >
          <label class="grid gap-1 text-sm font-medium"
            >Fällig am (Ortszeit dieses Geräts)<Input
              v-model="assignDue"
              type="datetime-local"
              :disabled="busy || !!warning"
          /></label>
          <Checkbox v-model="assignRequired" :disabled="busy || !!warning">Erforderlich</Checkbox>
          <Alert v-if="assignError" tone="destructive" role="alert">{{ assignError }}</Alert>
          <Button
            type="submit"
            shape="pill"
            class="justify-self-start"
            :disabled="busy || !!warning || !assignTitle.trim()"
            >Aufgabe zuweisen</Button
          >
        </form>
      </Disclosure>
      <Alert v-if="taskBulkNotice" tone="success" role="status">{{ taskBulkNotice }}</Alert>
      <Alert v-if="taskBulkError" tone="destructive" role="alert">{{ taskBulkError }}</Alert>
      <div
        v-if="taskBulkMode"
        role="region"
        aria-label="Mehrfachauswahl für Aufgaben"
        class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-primary/30 bg-surface-muted/40 px-3 py-2"
      >
        <span class="text-xs font-semibold tabular-nums">{{ selectedTaskIds.size }} ausgewählt</span>
        <div class="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || taskBulkBusy || !!warning"
            @click="selectAllTasks"
          >
            Alle auswählen
          </Button>
          <Button
            type="button"
            variant="tinted"
            size="sm"
            shape="pill"
            :disabled="busy || taskBulkBusy || !!warning || !bulkOpenTasks.length"
            @click="bulkSetTaskStatus('prepared')"
          >
            Vorbereitet ({{ bulkOpenTasks.length }})
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || taskBulkBusy || !!warning || !bulkDoneTasks.length"
            @click="bulkSetTaskStatus('open')"
          >
            Nicht vorbereitet ({{ bulkDoneTasks.length }})
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy || taskBulkBusy || !!warning || !bulkCancellableTasks.length"
            @click="bulkSetTaskStatus('cancelled')"
          >
            Abgebrochen ({{ bulkCancellableTasks.length }})
          </Button>
          <template v-if="row.can_manage">
            <template v-if="taskBulkConfirmArchive && bulkArchivableTasks.length">
              <Button
                type="button"
                variant="destructive"
                size="sm"
                shape="pill"
                :disabled="busy || taskBulkBusy || !!warning"
                @click="bulkArchiveTasks"
              >
                Archivieren bestätigen ({{ bulkArchivableTasks.length }})
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                shape="pill"
                :disabled="busy || taskBulkBusy"
                @click="taskBulkConfirmArchive = false"
              >
                Abbrechen
              </Button>
            </template>
            <Button
              v-else
              type="button"
              variant="outline"
              size="sm"
              shape="pill"
              class="text-danger"
              :disabled="busy || taskBulkBusy || !!warning || !bulkArchivableTasks.length"
              @click="taskBulkConfirmArchive = true"
            >
              Archivieren ({{ bulkArchivableTasks.length }})
            </Button>
          </template>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            shape="pill"
            :disabled="busy || taskBulkBusy || !selectedTaskIds.size"
            @click="clearTaskSelection"
          >
            Auswahl leeren
          </Button>
        </div>
      </div>
      <div
        v-if="row.tasks.length"
        class="flex flex-wrap items-center gap-2 border-t border-hairline/70 pt-3 text-xs"
      >
        <SearchField
          v-if="row.tasks.length > 5"
          v-model="taskSearch"
          class="min-w-44 flex-1"
          label="Aufgaben durchsuchen"
          placeholder="Titel oder zuständige Person"
        />
        <Button
          size="sm"
          shape="pill"
          :variant="taskStateFilter === 'all' ? 'default' : 'outline'"
          :aria-pressed="taskStateFilter === 'all'"
          @click="taskStateFilter = 'all'"
        >
          Alle ({{ row.tasks.length }})
        </Button>
        <Button
          size="sm"
          shape="pill"
          :variant="taskStateFilter === 'open' ? 'default' : 'outline'"
          :aria-pressed="taskStateFilter === 'open'"
          @click="taskStateFilter = 'open'"
        >
          Offen
        </Button>
        <Button
          size="sm"
          shape="pill"
          :variant="taskStateFilter === 'prepared' ? 'default' : 'outline'"
          :aria-pressed="taskStateFilter === 'prepared'"
          @click="taskStateFilter = 'prepared'"
        >
          Vorbereitet
        </Button>
        <Button
          size="sm"
          shape="pill"
          :variant="taskStateFilter === 'cancelled' ? 'default' : 'outline'"
          :aria-pressed="taskStateFilter === 'cancelled'"
          @click="taskStateFilter = 'cancelled'"
        >
          Abgebrochen
        </Button>
        <Button
          size="sm"
          shape="pill"
          :variant="mineTasksOnly ? 'brand' : 'outline'"
          :aria-pressed="mineTasksOnly"
          @click="mineTasksOnly = !mineTasksOnly"
        >
          Meine Aufgaben
        </Button>
      </div>
      <p v-if="!row.tasks.length" class="border-t border-hairline/80 pt-3 text-muted-foreground">
        Noch keine Aufgaben angelegt.
      </p>
      <div
        v-else-if="!filteredTasks.length"
        class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3 text-muted-foreground"
      >
        <p>Keine Aufgaben entsprechen den aktuellen Filtern.</p>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          shape="pill"
          @click="
            () => {
              taskSearch = ''
              taskStateFilter = 'all'
              mineTasksOnly = false
            }
          "
        >
          Filter zurücksetzen
        </Button>
      </div>
      <div v-for="task in filteredTasks" :key="task.id" class="grid gap-3 border-t border-hairline/80 pt-3">
        <form
          v-if="row.can_manage && editingTaskId === task.id"
          class="grid min-w-0 gap-3"
          @submit.prevent="saveEditedTask(task)"
        >
          <FieldLabel label="Titel">
            <Input v-model="editTaskTitle" maxlength="500" required :disabled="busy || !!warning" />
          </FieldLabel>
          <FieldLabel label="Zuständige Person">
            <Select v-model="editTaskResponsible" :disabled="busy || !!warning">
              <option
                v-if="!row.responsible_people.some((person) => person.id === task.responsible_user_id)"
                :value="task.responsible_user_id"
              >
                {{ task.responsible_name }}
              </option>
              <option v-for="person in row.responsible_people" :key="person.id" :value="person.id">
                {{ person.display_name }}
              </option>
            </Select>
          </FieldLabel>
          <FieldLabel label="Fälligkeit (Ortszeit dieses Geräts)">
            <Input v-model="editTaskDue" type="datetime-local" :disabled="busy || !!warning" />
          </FieldLabel>
          <Checkbox v-model="editTaskRequired" :disabled="busy || !!warning">Erforderlich</Checkbox>
          <Alert v-if="editTaskError" tone="destructive">{{ editTaskError }}</Alert>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" size="sm" shape="pill" :disabled="busy || !!warning">Speichern</Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="busy"
              @click="cancelEditTask"
            >
              Abbrechen
            </Button>
          </div>
        </form>
        <div v-else class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-start gap-2.5">
            <Checkbox
              v-if="taskBulkMode && (task.can_complete || row.can_manage)"
              :model-value="selectedTaskIds.has(task.id)"
              :disabled="busy || taskBulkBusy || !!warning"
              :aria-label="task.title + ' auswählen'"
              class="mt-0.5 min-h-6 shrink-0 gap-0"
              @update:model-value="toggleTaskSelect(task.id)"
            />
            <div class="space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <p
                  :class="
                    effectiveTaskStatus(task) === 'cancelled' ? 'text-muted-foreground line-through' : ''
                  "
                >
                  {{ task.title }}
                </p>
                <Badge :variant="taskStatusMeta[effectiveTaskStatus(task)].variant">
                  {{
                    pendingTasks.has(task.id)
                      ? 'Speichert …'
                      : taskStatusMeta[effectiveTaskStatus(task)].label
                  }}
                </Badge>
                <Badge v-if="task.required" variant="outline">Erforderlich</Badge>
              </div>
              <p class="text-muted-foreground tabular-nums">
                {{ task.responsible_name }} {{ task.due_at ? courseTime(task.due_at, row.time_zone) : '' }}
              </p>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <div
              v-if="task.can_complete"
              role="group"
              :aria-label="`Status für ${task.title}`"
              class="inline-flex flex-wrap items-center gap-1 rounded-2xl border border-hairline bg-surface-muted/40 p-0.5 sm:rounded-full"
            >
              <Button
                v-for="opt in taskStatusOptions"
                :key="opt.value"
                type="button"
                size="sm"
                shape="pill"
                :variant="effectiveTaskStatus(task) === opt.value ? 'default' : 'ghost'"
                class="min-h-8 px-2.5 text-xs"
                :aria-pressed="effectiveTaskStatus(task) === opt.value"
                :disabled="pendingTasks.has(task.id) || !!warning || effectiveTaskStatus(task) === opt.value"
                @click="void toggleTaskRow(task.id, opt.value)"
              >
                {{ opt.label }}
              </Button>
            </div>
            <template v-if="row.can_manage">
              <Button
                variant="outline"
                size="sm"
                shape="pill"
                :disabled="busy || !!warning"
                @click="startEditTask(task)"
              >
                Bearbeiten
              </Button>
              <template v-if="confirmArchiveTaskId === task.id">
                <Button
                  variant="destructive"
                  size="sm"
                  shape="pill"
                  :disabled="busy || !!warning"
                  @click="archiveTask(task)"
                >
                  Archivieren bestätigen
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  shape="pill"
                  :disabled="busy"
                  @click="confirmArchiveTaskId = ''"
                >
                  Abbrechen
                </Button>
              </template>
              <Button
                v-else
                variant="outline"
                size="sm"
                shape="pill"
                class="text-danger"
                :disabled="busy || !!warning"
                @click="confirmArchiveTaskId = task.id"
              >
                Archivieren
              </Button>
            </template>
          </div>
        </div>
      </div>
    </Card>
    <Button variant="tinted" shape="pill" class="justify-self-start" @click="reload"
      ><RefreshCw aria-hidden="true" />Stand aktualisieren</Button
    >
  </div>
</template>
