<script setup lang="ts">
import { Archive, FolderOpen } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { z } from 'zod'
import CourseOrderRow from '~/components/molecules/CourseOrderRow.vue'
import CourseSchedule from '~/components/molecules/CourseSchedule.vue'
import CourseOverview from '~/components/organisms/CourseOverview.vue'
import FileList from '~/components/organisms/FileList.vue'
import { usePortal } from '~/composables/usePortal'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { hasJobStaffRole } from '../../../shared/auth/internal-capabilities'
import {
  decideCompanyLecturer,
  readCompanyLecturerDecisions,
  readCompanyRejectedLecturers,
  releaseCompanyRejection,
  type CompanyLecturerDecision,
  type CompanyRejectedLecturer,
} from '~/lib/company-lecturer-decisions'
import { blockLecturerForCompany } from '~/lib/company-roster'
import { downloadDocument } from '~/lib/document-download'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import type { LibraryFile } from '~/lib/files'
import { formatCurrencyDe } from '~/lib/format-cache'
import { jobError, readJob, type JobDetail } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import {
  fetchPortalQuery,
  invalidateDomainQueries,
  invalidatePortalQueries,
  peekPortalQuery,
  portalDomainKey,
} from '~/lib/query-client'
import { scopedRpc, type RequestContext } from '~/lib/scoped-rpc'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Select from '~/components/ui/Select.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
import type { CourseDetail, CourseOrder, PriceView } from '~/lib/course-library'

const CourseDelivery = defineAsyncComponent(() => import('~/components/templates/CourseDelivery.vue'))
const JobPublishDraft = defineAsyncComponent(() => import('~/components/templates/JobPublishDraft.vue'))
const CompanyLecturerDecisionsList = defineAsyncComponent(
  () => import('~/components/organisms/CompanyLecturerDecisionsList.vue'),
)
const CourseRoom = defineAsyncComponent(() => import('~/components/templates/CourseRoom.vue'))
const CourseLtiTools = defineAsyncComponent(() => import('~/components/templates/CourseLtiTools.vue'))
const CourseSeriesRevision = defineAsyncComponent(
  () => import('~/components/templates/CourseSeriesRevision.vue'),
)
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const FileTransfer = defineAsyncComponent(() => import('~/components/templates/FileTransfer.vue'))

const feeRowsSchema = z.array(
  z.object({
    job_id: z.uuid(),
    total_amount: z.number().nonnegative().nullable(),
    currency: z.string().regex(/^[A-Z]{3}$/),
  }),
)
const archiveLifecycleSchema = z.object({
  version: z.int().nonnegative(),
  can_manage: z.boolean(),
  status: z.string().optional(),
  claims: z.array(z.unknown()).optional(),
  confirmed_count: z.int().nonnegative().optional(),
})

const jobDocumentSchema = z.object({
  id: z.uuid(),
  owner_id: z.uuid(),
  uploaded_by: z.uuid(),
  scope: z.enum(['personal', 'room', 'job_before', 'job_after']),
  kind: z.string(),
  room_id: z.uuid().nullable(),
  job_id: z.uuid().nullable(),
  original_name: z.string(),
  mime_type: z.string(),
  size_bytes: z.int().nonnegative(),
  status: z.string(),
  current_version_id: z.uuid().nullable(),
  created_at: z.iso.datetime({ offset: true }),
  deleted_at: z.null(),
  personal_tags: z.array(z.string()),
  personal_folder: z.string(),
  personal_version: z.int().nonnegative(),
})
const jobDocumentsPageSchema = z.object({ items: z.array(jobDocumentSchema).max(40) })

const props = defineProps<{
  course: CourseDetail
  manageOrders: boolean
  showPrices: boolean
  price?: PriceView
}>()
const emit = defineEmits<{ priceRequest: [id: string]; reload: [] }>()
const route = useRoute()
const config = useRuntimeConfig().public
const portal = usePortal()
const { permissions, session } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles(() => false)
const router = useRouter()
const { capabilities } = useInstallation()
const allowedSections = [
  'dates',
  'jobs',
  'delivery',
  'materials',
  'teaching',
  'assignments',
  'submissions',
  'lti',
] as const
const roomSections = ['materials', 'teaching', 'assignments', 'submissions'] as const

const isCompanyViewer = computed(
  () =>
    Boolean(props.course.organisation_id) &&
    !props.manageOrders &&
    rolesLoaded.value &&
    roles.value.includes('client') &&
    !hasJobStaffRole(roles.value),
)

type JobDecisionState = {
  decisions?: CompanyLecturerDecision[]
  rejected?: CompanyRejectedLecturer[]
  loading: boolean
  busy: boolean
  error: string
  notice: string
}

const decisionStates = shallowRef<Record<string, JobDecisionState>>({})
let decisionController: AbortController | undefined

type JobStaffingState = {
  open: boolean
  loading: boolean
  failure?: 'denied' | 'unavailable'
  error: string
  detail?: JobDetail
}

const staffingStates = shallowRef<Record<string, JobStaffingState>>({})
let staffingController: AbortController | undefined

const isTeachingRole = computed(() =>
  roles.value.some((role) => role === 'lecturer' || role === 'senior_lecturer'),
)
const emptySelection: ReadonlySet<string> = new Set()
const fileJobId = ref(props.course.jobs[0]?.id ?? '')
const jobFiles = shallowRef<LibraryFile[]>([])
const filesLoading = ref(false)
const filesError = ref('')
const filesNotice = ref('')
const uploadOpen = ref(false)
const fileCtx = shallowRef<RequestContext>()
let filesController: AbortController | undefined

const canManageCommission = computed(
  () =>
    permissions.value.includes('jobs.manage') ||
    permissions.value.includes('finance.gross.read') ||
    permissions.value.includes('courses.manage'),
)
const isManagerViewer = computed(
  () => permissions.value.includes('jobs.manage') || permissions.value.includes('courses.manage'),
)
const feeSummary = shallowRef<string | null>(null)
function refreshManagerFeeSummary(actor: string, jobs: readonly CourseOrder[]) {
  const formatted: string[] = []
  for (const job of jobs.filter((item) => !item.company_internal).slice(0, 5)) {
    const cached = peekPortalQuery<JobDetail>(portalDomainKey(actor, `course-job-detail:${job.id}`))
    if (cached && !cached.company_internal && cached.total_amount !== null) {
      formatted.push(formatCurrencyDe(cached.total_amount, cached.currency))
    }
  }
  feeSummary.value = formatted.length ? formatted.join(' · ') : null
}
watch(
  [() => props.course.id, () => props.course.jobs, () => session.value?.user.id, isManagerViewer],
  async ([runId, jobs, actor, manager], _, cleanup) => {
    feeSummary.value = null
    if (!portal || !actor || !jobs.length) return
    const externalJobs = jobs.filter((job) => !job.company_internal)
    if (!externalJobs.length) return
    if (manager) {
      refreshManagerFeeSummary(actor, externalJobs)
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    const { signal } = controller
    try {
      const assignedToActor = externalJobs.filter((job) =>
        (job.job_claims ?? []).some((claim) => claim.lecturer_id === actor),
      )
      if (!assignedToActor.length) return
      const currentSession = session.value
      if (!currentSession) return
      const ids = assignedToActor.slice(0, 5).map((job) => job.id)
      const data = await fetchPortalQuery(
        {
          userId: actor,
          key: `course-own-fees:${runId}:${[...ids].sort().join(',')}`,
          ttlMs: 30_000,
          signal,
        },
        (sharedSignal) =>
          sessionRequest(
            portal,
            currentSession,
            'my_assignment_fees',
            { p_actor: actor, p_job_ids: ids },
            sharedSignal,
          ),
      )
      if (signal.aborted) return
      const parsed = feeRowsSchema.safeParse(data)
      if (!parsed.success) return
      const amounts = parsed.data.filter((item) => item.total_amount !== null)
      if (amounts.length) {
        feeSummary.value = amounts
          .map((item) => formatCurrencyDe(item.total_amount!, item.currency))
          .join(' · ')
      }
    } catch {
      // Fee display is supplementary; missing or restricted fees stay omitted.
    }
  },
  { immediate: true },
)

const canDeleteJob = ref(false)
const directEditTarget = shallowRef<CourseOrder>()
const archiveTarget = shallowRef<CourseOrder>()
const deleteTarget = shallowRef<CourseOrder>()
const jobActionBusy = ref(false)
const jobActionNotice = ref('')
const jobActionError = ref('')
const deletionCtx = shallowRef<DeletionContext>()
let deletionController: AbortController | undefined
let jobActionController: AbortController | undefined

function resetDecisions() {
  decisionController?.abort()
  decisionController = undefined
  decisionStates.value = {}
}

function resetStaffing() {
  staffingController?.abort()
  staffingController = undefined
  staffingStates.value = {}
}

function resetFiles() {
  filesController?.abort()
  filesController = undefined
  fileCtx.value = undefined
  jobFiles.value = []
  filesLoading.value = false
  filesError.value = ''
  filesNotice.value = ''
  uploadOpen.value = false
  fileJobId.value = props.course.jobs[0]?.id ?? ''
}

function resetJobActions() {
  deletionController?.abort()
  deletionController = undefined
  jobActionController?.abort()
  jobActionController = undefined
  deletionCtx.value = undefined
  canDeleteJob.value = false
  directEditTarget.value = undefined
  archiveTarget.value = undefined
  deleteTarget.value = undefined
  jobActionBusy.value = false
  jobActionNotice.value = ''
  jobActionError.value = ''
}

function resetAll() {
  resetDecisions()
  resetStaffing()
  resetFiles()
  resetJobActions()
}

function ensureFileContext() {
  const current = session.value
  if (!portal || !current) return undefined
  if (!filesController || filesController.signal.aborted) {
    filesController = new AbortController()
    fileCtx.value = {
      client: portal,
      session: current,
      permissions: permissions.value,
      signal: filesController.signal,
    }
  }
  return fileCtx.value
}

async function loadJobFiles() {
  const jobId = fileJobId.value
  filesError.value = ''
  filesNotice.value = ''
  jobFiles.value = []
  if (!jobId) return
  const ctx = ensureFileContext()
  if (!ctx) return
  filesLoading.value = true
  try {
    const raw = await fetchPortalQuery(
      { userId: ctx.session.user.id, key: `course-job-files:${jobId}`, ttlMs: 25_000, signal: ctx.signal },
      (sharedSignal) =>
        scopedRpc({ ...ctx, signal: sharedSignal }, 'document_discovery', {
          p_search: '',
          p_tag: '',
          p_folder: null,
          p_owner: null,
          p_kind: '',
          p_job: jobId,
          p_before_at: null,
          p_before_id: null,
          p_limit: 40,
        }),
    )
    if (ctx.signal.aborted) return
    jobFiles.value = jobDocumentsPageSchema.parse(raw).items
  } catch {
    if (!ctx.signal.aborted) filesError.value = 'Kurs-Dokumente konnten nicht geladen werden.'
  } finally {
    if (!ctx.signal.aborted) filesLoading.value = false
  }
}

async function downloadJobFile(item: LibraryFile) {
  filesError.value = ''
  if (item.status !== 'clean' || !item.current_version_id) {
    filesError.value = 'Diese Datei wird noch geprüft und steht noch nicht zum Download bereit.'
    return
  }
  const ctx = ensureFileContext()
  if (!ctx) return
  try {
    await downloadDocument({
      client: ctx.client,
      session: ctx.session,
      config,
      signal: ctx.signal,
      documentId: item.id,
      expectedVersionId: item.current_version_id,
    })
  } catch {
    if (!ctx.signal.aborted) filesError.value = 'Datei konnte nicht heruntergeladen werden.'
  }
}

function onMaterialSaved() {
  uploadOpen.value = false
  filesNotice.value = 'Datei hochgeladen.'
  invalidatePortalQueries('course-job-files:')
  void loadJobFiles()
}

watch([() => props.course.id, () => session.value?.user.id], resetAll)
onScopeDispose(resetAll)

function staffingStateFor(jobId: string): JobStaffingState {
  return staffingStates.value[jobId] ?? { open: false, loading: false, error: '' }
}

function patchStaffingState(jobId: string, patch: Partial<JobStaffingState>) {
  staffingStates.value = {
    ...staffingStates.value,
    [jobId]: { ...staffingStateFor(jobId), ...patch },
  }
}

async function loadJobDetail(jobId: string, force = false) {
  const current = session.value
  if (!portal || !current) {
    patchStaffingState(jobId, {
      loading: false,
      failure: 'denied',
      error: 'Auftragsdetails können ohne Anmeldung nicht geladen werden.',
    })
    return
  }
  staffingController ??= new AbortController()
  const signal = staffingController.signal
  patchStaffingState(jobId, { loading: true, failure: undefined, error: '' })
  try {
    const detail = await fetchPortalQuery(
      { userId: current.user.id, key: `course-job-detail:${jobId}`, ttlMs: 30_000, force, signal },
      (sharedSignal) => readJob(portal, current, jobId, sharedSignal),
    )
    if (signal.aborted) return
    patchStaffingState(jobId, { detail, loading: false, failure: undefined, error: '' })
    if (isManagerViewer.value) refreshManagerFeeSummary(current.user.id, props.course.jobs)
  } catch (error) {
    if (signal.aborted) return
    const failure = jobError(error)
    patchStaffingState(jobId, {
      loading: false,
      failure,
      error:
        failure === 'denied'
          ? 'Keine Berechtigung für die Auftragsdetails.'
          : 'Auftragsdetails konnten nicht geladen werden.',
    })
  }
}

function toggleStaffing(jobId: string, open: boolean) {
  patchStaffingState(jobId, { open })
  const state = staffingStateFor(jobId)
  if (open && !state.detail && !state.loading) void loadJobDetail(jobId)
}

function onStaffingChanged(jobId: string) {
  invalidateDomainQueries(
    `course-job-detail:${jobId}`,
    `course-job-fee:${jobId}`,
    'course-own-fees:',
    `course-detail:${props.course.id}`,
    'course-list:',
    'course-facets',
    'course-readiness-batch:',
    'agenda',
    'orders:',
    'dashboard',
  )
  void loadJobDetail(jobId, true)
  emit('reload')
}

function stateFor(jobId: string): JobDecisionState {
  return decisionStates.value[jobId] ?? { loading: false, busy: false, error: '', notice: '' }
}

function patchDecisionState(jobId: string, patch: Partial<JobDecisionState>) {
  decisionStates.value = {
    ...decisionStates.value,
    [jobId]: { ...stateFor(jobId), ...patch },
  }
}

function decisionContext() {
  const current = session.value
  if (!portal || !current) return undefined
  decisionController ??= new AbortController()
  return {
    client: portal,
    session: current,
    signal: decisionController.signal,
    permissions: permissions.value,
  }
}

async function loadDecisions(jobId: string, preserveNotice = false) {
  const ctx = decisionContext()
  if (!ctx) return
  patchDecisionState(jobId, { loading: true, error: '', ...(preserveNotice ? {} : { notice: '' }) })
  try {
    const [decisions, rejected] = await fetchPortalQuery(
      {
        userId: ctx.session.user.id,
        key: `course-lecturer-decisions:${jobId}`,
        ttlMs: 25_000,
        force: preserveNotice,
        signal: ctx.signal,
      },
      (sharedSignal) =>
        Promise.all([
          readCompanyLecturerDecisions({ ...ctx, signal: sharedSignal }, jobId),
          readCompanyRejectedLecturers({ ...ctx, signal: sharedSignal }, jobId),
        ]),
    )
    if (ctx.signal.aborted) return
    patchDecisionState(jobId, { decisions, rejected, loading: false })
  } catch {
    if (!ctx.signal.aborted)
      patchDecisionState(jobId, {
        loading: false,
        error: 'Dozentenentscheidungen konnten nicht geladen werden.',
      })
  }
}

async function submitDecision(
  jobId: string,
  claimId: string,
  decision: 'accepted' | 'rejected',
  options?: { block: boolean; lecturerId: string; lecturerName: string },
) {
  const ctx = decisionContext()
  if (!ctx || stateFor(jobId).busy) return
  patchDecisionState(jobId, { busy: true, error: '', notice: '' })
  try {
    await decideCompanyLecturer(ctx, claimId, decision)
    if (ctx.signal.aborted) return
    let blockSuffix = ''
    if (decision === 'rejected' && options?.block && props.course.organisation_id) {
      try {
        const outcome = await blockLecturerForCompany(
          (route, ...args) => scopedRpc(ctx, route, ...args),
          props.course.organisation_id,
          options.lecturerId,
          options.lecturerName,
        )
        if (outcome === 'blocked') blockSuffix = ' Die Lehrkraft wurde auch für weitere Kurse gesperrt.'
        else if (outcome === 'already_blocked')
          blockSuffix = ' Die Lehrkraft war bereits für weitere Kurse gesperrt.'
        else
          blockSuffix =
            ' Hinweis: Die Sperre für weitere Kurse konnte hier nicht gesetzt werden (bitte unter Unternehmen → Dozenten & Sperren prüfen).'
      } catch {
        blockSuffix =
          ' Hinweis: Die Sperre für weitere Kurse konnte hier nicht gesetzt werden (bitte unter Unternehmen → Dozenten & Sperren prüfen).'
      }
    }
    if (ctx.signal.aborted) return
    await loadDecisions(jobId, true)
    if (ctx.signal.aborted) return
    const updated = stateFor(jobId).decisions?.find((item) => item.claim_id === claimId)
    const notice =
      decision === 'accepted'
        ? 'Lehrkraft wurde akzeptiert.'
        : updated?.status === 'review_required'
          ? 'Für diese Zuweisung bestehen bereits Rechnungen. Die Finanzprüfung zur Entfernung wurde ausgelöst.' +
            blockSuffix
          : 'Lehrkraft wurde entfernt.' + blockSuffix
    patchDecisionState(jobId, { busy: false, notice })
    invalidateCourseAndJobCaches(jobId)
    emit('reload')
  } catch {
    if (!ctx.signal.aborted)
      patchDecisionState(jobId, {
        busy: false,
        error: 'Entscheidung konnte nicht gespeichert werden. Bitte aktuellen Stand prüfen.',
      })
  }
}

async function undoRejection(jobId: string, claimId: string) {
  const ctx = decisionContext()
  if (!ctx || stateFor(jobId).busy) return
  patchDecisionState(jobId, { busy: true, error: '', notice: '' })
  try {
    await releaseCompanyRejection(ctx, claimId)
    if (ctx.signal.aborted) return
    patchDecisionState(jobId, { busy: false, notice: 'Ablehnung wurde aufgehoben.' })
    await loadDecisions(jobId, true)
    invalidateCourseAndJobCaches(jobId)
    emit('reload')
  } catch {
    if (!ctx.signal.aborted)
      patchDecisionState(jobId, {
        busy: false,
        error: 'Ablehnung konnte nicht aufgehoben werden. Bitte aktuellen Stand prüfen.',
      })
  }
}

/** The learning-management tabs only make sense while the installation offers an LMS. */
const lmsTabs = ['teaching', 'assignments', 'submissions', 'lti']
const lmsAvailable = computed(
  () => !capabilities.value || capabilities.value.academy || capabilities.value.lms,
)
const requestedSection = computed(() => {
  if (
    typeof route.query.section === 'string' &&
    (allowedSections as readonly string[]).includes(route.query.section)
  )
    return route.query.section
  if (typeof route.query.assignment === 'string' && route.query.assignment) return 'assignments'
  return 'overview'
})
const section = computed({
  get: () =>
    !lmsAvailable.value && lmsTabs.includes(requestedSection.value) ? 'overview' : requestedSection.value,
  set(value: string) {
    void router.replace({ query: { ...route.query, section: value === 'overview' ? undefined : value } })
  },
})

const roomSection = computed(() => roomSections.find((area) => area === section.value))
const orderRows = computed(() =>
  props.course.jobs.map((job) => ({
    job,
    staffing: staffingStateFor(job.id),
    decisions: stateFor(job.id),
  })),
)
const tabs = computed<TabItem[]>(() =>
  [
    { value: 'overview', label: 'Übersicht' },
    { value: 'dates', label: 'Termine (' + props.course.course_sessions.length + ')' },
    { value: 'jobs', label: 'Aufträge (' + props.course.jobs.length + ')' },
    { value: 'materials', label: 'Materialien' },
    { value: 'delivery', label: 'Ort & Zugang' },
    { value: 'teaching', label: 'Unterricht' },
    { value: 'assignments', label: 'Aufgaben' },
    { value: 'submissions', label: 'Abgaben' },
    { value: 'lti', label: 'Externe Tools' },
  ].filter((tab) => lmsAvailable.value || !lmsTabs.includes(tab.value)),
)
watch(
  [section, lmsAvailable, fileJobId, () => props.course.id, () => session.value?.user.id],
  ([currentSection, hasLms, jobId]) => {
    if (currentSection === 'materials' && !hasLms && !props.course.archived_at && jobId) {
      void loadJobFiles()
    }
  },
  { immediate: true },
)

watch(
  [section, () => props.manageOrders, () => session.value?.user.id],
  ([currentSection, canManage, userId]) => {
    if (currentSection !== 'jobs' || !canManage || !portal || !userId || !session.value) return
    if (deletionCtx.value && deletionCtx.value.session.user.id === userId) return
    deletionController?.abort()
    const active = new AbortController()
    deletionController = active
    const ctx: DeletionContext = { client: portal, session: session.value, signal: active.signal }
    deletionCtx.value = ctx
    void deletionAccess(ctx)
      .then((access) => {
        if (!active.signal.aborted) canDeleteJob.value = access.kinds.includes('job')
      })
      .catch(() => {
        if (!active.signal.aborted) canDeleteJob.value = false
      })
  },
  { immediate: true },
)

function invalidateCourseAndJobCaches(jobId?: string) {
  invalidateDomainQueries(
    ...(jobId ? [`course-job-detail:${jobId}`, `course-job-fee:${jobId}`, `course-commission:${jobId}`] : []),
    'course-own-fees:',
    `course-detail:${props.course.id}`,
    'course-list:',
    'course-facets',
    'course-readiness-batch:',
    'agenda',
    'orders:',
    'dashboard',
  )
}

function openDirectEdit(order: CourseOrder) {
  jobActionNotice.value = ''
  jobActionError.value = ''
  directEditTarget.value = order
}

function openDeleteJob(order: CourseOrder) {
  const currentSession = session.value
  if (!portal || !currentSession || !canDeleteJob.value) return
  jobActionNotice.value = ''
  jobActionError.value = ''
  if (!deletionCtx.value || deletionCtx.value.signal.aborted) {
    deletionController?.abort()
    deletionController = new AbortController()
    deletionCtx.value = { client: portal, session: currentSession, signal: deletionController.signal }
  } else {
    deletionCtx.value = { ...deletionCtx.value, session: currentSession }
  }
  deleteTarget.value = order
}

function onJobEdited() {
  const jobId = directEditTarget.value?.id
  directEditTarget.value = undefined
  jobActionNotice.value = 'Auftrag aktualisiert.'
  jobActionError.value = ''
  invalidateCourseAndJobCaches(jobId)
  if (jobId && staffingStateFor(jobId).open) void loadJobDetail(jobId, true)
  emit('reload')
}

function onJobDeleted() {
  const target = deleteTarget.value
  deleteTarget.value = undefined
  jobActionNotice.value = target ? `„${target.title}“ wurde endgültig gelöscht.` : 'Auftrag gelöscht.'
  jobActionError.value = ''
  invalidateCourseAndJobCaches(target?.id)
  emit('reload')
}

async function confirmArchiveJob() {
  const target = archiveTarget.value
  const currentSession = session.value
  if (!target || !portal || !currentSession || jobActionBusy.value) return
  jobActionController?.abort()
  const active = new AbortController()
  jobActionController = active
  jobActionBusy.value = true
  jobActionNotice.value = ''
  jobActionError.value = ''
  try {
    const rawLifecycle = await sessionRequest(
      portal,
      currentSession,
      'job_lifecycle',
      { p_job_id: target.id },
      active.signal,
    )
    const lifecycle = archiveLifecycleSchema.parse(rawLifecycle)
    const hasConfirmed = (lifecycle.confirmed_count ?? 0) > 0 || (lifecycle.claims?.length ?? 0) > 0
    if (!lifecycle.can_manage || lifecycle.status === 'archived' || hasConfirmed) {
      archiveTarget.value = undefined
      jobActionError.value = 'Dieser Auftrag kann derzeit nicht archiviert werden.'
      return
    }
    const receipt = await sessionRequest(
      portal,
      currentSession,
      'manage_job_offer',
      {
        p_job_id: target.id,
        p_expected_version: lifecycle.version,
        p_action: 'archived',
        p_payload: {},
        p_request_id: crypto.randomUUID(),
      },
      active.signal,
    )
    if (receipt !== target.id) throw new Error('unconfirmed')
    if (active.signal.aborted) return
    archiveTarget.value = undefined
    jobActionNotice.value = `„${target.title}“ wurde archiviert.`
    invalidateCourseAndJobCaches(target.id)
    emit('reload')
  } catch {
    if (!active.signal.aborted) {
      archiveTarget.value = undefined
      jobActionError.value = 'Der Auftrag konnte nicht archiviert werden.'
    }
  } finally {
    if (jobActionController === active) {
      jobActionController = undefined
      jobActionBusy.value = false
    }
  }
}
</script>
<template>
  <div class="grid min-w-0 gap-4">
    <Tabs
      v-model="section"
      :items="tabs"
      label="Kursbereich"
      activation-mode="manual"
      class="min-w-0 gap-4 text-sm"
      list-class="grid w-full grid-cols-2 gap-1.5 rounded-2xl p-1.5 max-sm:flex max-sm:flex-nowrap max-sm:overflow-x-auto sm:grid-cols-3 lg:grid-cols-5"
      trigger-class="min-h-10 shrink-0 whitespace-nowrap px-2.5 text-xs"
    >
      <template #overview>
        <CourseOverview
          :course="course"
          :can-open-job="!isCompanyViewer"
          :fee-summary="feeSummary"
          @open-jobs="section = 'jobs'"
          @open-reviews="void router.push('/my-reviews')"
        />
      </template>
      <template #delivery>
        <CourseDelivery v-if="section === 'delivery'" :course="course" @reload="$emit('reload')" />
      </template>
      <template #dates>
        <CourseSchedule
          :run="course.id"
          :sessions="course.course_sessions"
          :zone="course.time_zone"
          :visible="course.published && !course.archived_at"
        />
        <CourseSeriesRevision
          v-if="!course.archived_at && permissions.includes('courses.manage')"
          :run="course.id"
          @changed="$emit('reload')"
        />
      </template>
      <template #jobs>
        <div class="grid gap-3">
          <Alert v-if="jobActionNotice" tone="success" role="status">{{ jobActionNotice }}</Alert>
          <Alert v-if="jobActionError" tone="destructive" role="alert">{{ jobActionError }}</Alert>
          <ul v-if="orderRows.length" class="space-y-2">
            <CourseOrderRow
              v-for="entry in orderRows"
              :key="entry.job.id"
              :order="entry.job"
              :actor="session?.user.id"
              :show-prices="showPrices"
              :price="price?.job === entry.job.id ? price : undefined"
              :can-open-job="!isCompanyViewer"
              :can-edit="manageOrders && !course.archived_at"
              :can-archive="
                manageOrders && entry.job.status !== 'archived' && (entry.job.job_claims?.length ?? 0) === 0
              "
              :can-delete="canDeleteJob"
              :action-busy="jobActionBusy"
              @price-request="$emit('priceRequest', $event)"
              @edit="openDirectEdit(entry.job)"
              @archive="archiveTarget = entry.job"
              @delete="openDeleteJob(entry.job)"
            >
              <JobPublishDraft
                v-if="
                  manageOrders &&
                  !course.archived_at &&
                  (entry.job.status === 'draft' || entry.job.status === 'published')
                "
                :job-id="entry.job.id"
                :published="entry.job.status === 'published'"
                @changed="$emit('reload')"
              />
              <Disclosure
                v-if="manageOrders"
                :open="entry.staffing.open"
                label="Besetzung, Zuweisung & Preise verwalten"
                content-class="space-y-3"
                @toggle="(open) => toggleStaffing(entry.job.id, open)"
              >
                <template v-if="entry.staffing.open">
                  <AsyncState v-if="entry.staffing.loading" state="loading" variant="detail" :count="2" />
                  <AsyncState
                    v-else-if="entry.staffing.error"
                    :state="entry.staffing.failure ?? 'unavailable'"
                    :message="entry.staffing.error"
                    @retry="loadJobDetail(entry.job.id, true)"
                  />
                  <template v-else-if="entry.staffing.detail">
                    <JobStaffing
                      :key="entry.job.id"
                      :job="entry.staffing.detail"
                      @changed="onStaffingChanged(entry.job.id)"
                    />
                    <JobCommission
                      v-if="
                        !entry.job.company_internal &&
                        !entry.staffing.detail.dispatch_only &&
                        canManageCommission &&
                        capabilities
                      "
                      :key="'commission-' + entry.job.id"
                      :job="entry.staffing.detail"
                      :internal="capabilities.edition === 'internal'"
                      @saved="onStaffingChanged(entry.job.id)"
                    />
                  </template>
                  <div class="flex flex-wrap gap-2">
                    <Button size="sm" variant="outline" shape="pill" as-child>
                      <NuxtLink :to="{ path: '/jobs', query: { job: entry.job.id } }">
                        Im Auftragsbereich öffnen
                      </NuxtLink>
                    </Button>
                    <Button size="sm" variant="outline" shape="pill" as-child>
                      <NuxtLink :to="{ path: '/job-board', query: { job: entry.job.id } }">
                        Auf dem Job-Board öffnen
                      </NuxtLink>
                    </Button>
                  </div>
                </template>
              </Disclosure>
              <CompanyLecturerDecisionsList
                v-if="isCompanyViewer"
                :decisions="entry.decisions.decisions"
                :rejected="entry.decisions.rejected"
                :loading="entry.decisions.loading"
                :busy="entry.decisions.busy"
                :error="entry.decisions.error"
                :notice="entry.decisions.notice"
                :can-block="Boolean(course.organisation_id)"
                @load="loadDecisions(entry.job.id)"
                @decide="
                  (claimId, decision, options) => submitDecision(entry.job.id, claimId, decision, options)
                "
                @release="(claimId) => undoRejection(entry.job.id, claimId)"
              />
            </CourseOrderRow>
          </ul>
          <AsyncState v-else state="empty" message="Keine sichtbaren Aufträge für diese Durchführung." />
        </div>
      </template>
      <template #lti>
        <CourseLtiTools v-if="section === 'lti'" :run="course.id" :read-only="Boolean(course.archived_at)" />
      </template>
    </Tabs>
    <Alert v-if="roomSection && course.archived_at" tone="info">
      Für archivierte Kurse ist dieser Bereich geschlossen.
    </Alert>
    <Card
      v-else-if="section === 'materials' && !lmsAvailable"
      accent="blue"
      class="grid min-w-0 gap-4 rounded-2xl p-4"
    >
      <div class="grid gap-1">
        <h3 class="font-display text-base font-bold tracking-tight">Kurs-Dokumente &amp; Upload</h3>
        <Alert tone="info">
          Das LMS ist für diese Installation deaktiviert. Kurs- und Auftragsdokumente sowie der Upload bleiben
          hier verfügbar.
        </Alert>
      </div>
      <label v-if="course.jobs.length > 1" class="grid gap-1 text-xs font-medium text-muted-foreground">
        Auftrag auswählen
        <Select v-model="fileJobId">
          <option v-for="job in course.jobs" :key="job.id" :value="job.id">{{ job.title }}</option>
        </Select>
      </label>
      <Alert v-if="filesNotice" tone="success">{{ filesNotice }}</Alert>
      <Alert v-if="filesError" tone="destructive">{{ filesError }}</Alert>
      <AsyncState v-if="filesLoading" state="loading" variant="rows" :count="3" />
      <FileList
        v-else-if="jobFiles.length"
        :rows="jobFiles"
        :selecting="false"
        :selection="emptySelection"
        :batch-active="false"
        @inspect="downloadJobFile"
      />
      <AsyncState
        v-else
        state="empty"
        :message="
          course.jobs.length
            ? 'Keine Kurs- oder Auftragsdokumente hinterlegt.'
            : 'Noch kein Auftrag mit Dokumenten verknüpft.'
        "
      />
      <Disclosure
        :open="uploadOpen"
        label="Datei hochladen"
        content-class="grid gap-3 pt-2"
        @toggle="
          (open) => {
            uploadOpen = open
            if (open) ensureFileContext()
          }
        "
      >
        <FileTransfer
          v-if="uploadOpen && fileCtx"
          :ctx="fileCtx"
          :teaching="isTeachingRole"
          @saved="onMaterialSaved"
        />
      </Disclosure>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink to="/files">
            <FolderOpen class="size-4" aria-hidden="true" />
            Dateien &amp; Kursunterlagen öffnen
          </NuxtLink>
        </Button>
      </div>
    </Card>
    <template v-else-if="roomSection">
      <CourseRoom
        :teaching="roomSection === 'teaching'"
        :section="roomSection"
        :zone="course.time_zone"
        :run="course.id"
        :installation="capabilities ?? undefined"
        :company="Boolean(course.organisation_id) || (!manageOrders && !isCompanyViewer)"
      />
      <div v-if="section === 'materials'" class="flex flex-wrap gap-2">
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink to="/files">
            <FolderOpen class="size-4" aria-hidden="true" />
            Dateien &amp; Kursunterlagen öffnen
          </NuxtLink>
        </Button>
      </div>
    </template>
    <JobDirectEditDialog
      v-if="directEditTarget"
      :open="!!directEditTarget"
      :job-id="directEditTarget.id"
      :job-title="directEditTarget.title"
      @update:open="!$event && (directEditTarget = undefined)"
      @saved="onJobEdited"
    />
    <Dialog
      :open="!!archiveTarget"
      title="Auftrag archivieren"
      :description="archiveTarget?.title"
      @update:open="!$event && !jobActionBusy && (archiveTarget = undefined)"
    >
      <p class="text-sm">
        Der Auftrag „{{ archiveTarget?.title }}“ wird archiviert und aus der aktiven Auftragsbörse entfernt.
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" :disabled="jobActionBusy" @click="archiveTarget = undefined">
            Abbrechen
          </Button>
          <Button :disabled="jobActionBusy" @click="confirmArchiveJob">
            <Archive class="size-4" aria-hidden="true" />
            {{ jobActionBusy ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
    <PermanentDeletionDialog
      v-if="deleteTarget && deletionCtx"
      :open="!!deleteTarget"
      :ctx="deletionCtx"
      kind="job"
      :target-id="deleteTarget.id"
      :target-label="deleteTarget.title"
      @update:open="!$event && (deleteTarget = undefined)"
      @deleted="onJobDeleted"
    />
  </div>
</template>
