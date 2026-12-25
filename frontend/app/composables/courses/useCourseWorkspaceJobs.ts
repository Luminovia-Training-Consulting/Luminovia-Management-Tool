import { computed, ref, shallowRef, watch, type Ref } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { CourseDetail, CourseOrder } from '~/lib/course-library'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { formatCurrencyDe } from '~/lib/format-cache'
import { jobError, readJob, type JobDetail } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import {
  fetchPortalQuery,
  invalidateDomainQueries,
  peekPortalQuery,
  portalDomainKey,
} from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'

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

export type CourseJobStaffingState = {
  open: boolean
  loading: boolean
  failure?: 'denied' | 'unavailable'
  error: string
  detail?: JobDetail
}

export function useCourseWorkspaceJobs(
  getCourse: () => CourseDetail,
  manageOrders: () => boolean,
  section: Ref<string>,
  onReload: () => void,
) {
  const portal = usePortal()
  const { permissions, session } = usePortalAuth()

  const staffingStates = shallowRef<Record<string, CourseJobStaffingState>>({})
  let staffingController: AbortController | undefined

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

  const canDeleteJob = ref(false)
  const createJobOpen = ref(false)
  const directEditTarget = shallowRef<CourseOrder>()
  const archiveTarget = shallowRef<CourseOrder>()
  const deleteTarget = shallowRef<CourseOrder>()
  const jobActionBusy = ref(false)
  const jobActionNotice = ref('')
  const jobActionError = ref('')
  const deletionCtx = shallowRef<DeletionContext>()
  let deletionController: AbortController | undefined
  let jobActionController: AbortController | undefined

  function invalidateCourseAndJobCaches(jobId?: string) {
    invalidateDomainQueries(
      ...(jobId
        ? [`course-job-detail:${jobId}`, `course-job-fee:${jobId}`, `course-commission:${jobId}`]
        : []),
      'course-own-fees:',
      `course-detail:${getCourse().id}`,
      'course-list:',
      'course-facets',
      'course-readiness-batch:',
      'agenda',
      'orders:',
      'dashboard',
    )
  }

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
    [() => getCourse().id, () => getCourse().jobs, () => session.value?.user.id, isManagerViewer],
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

  watch(
    [section, manageOrders, () => session.value?.user.id],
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

  function resetStaffing() {
    staffingController?.abort()
    staffingController = undefined
    staffingStates.value = {}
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

  function staffingStateFor(jobId: string): CourseJobStaffingState {
    return staffingStates.value[jobId] ?? { open: false, loading: false, error: '' }
  }

  function patchStaffingState(jobId: string, patch: Partial<CourseJobStaffingState>) {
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
      if (isManagerViewer.value) refreshManagerFeeSummary(current.user.id, getCourse().jobs)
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
    invalidateCourseAndJobCaches(jobId)
    void loadJobDetail(jobId, true)
    onReload()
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
    onReload()
  }

  function onJobDeleted() {
    const target = deleteTarget.value
    deleteTarget.value = undefined
    jobActionNotice.value = target ? `„${target.title}“ wurde endgültig gelöscht.` : 'Auftrag gelöscht.'
    jobActionError.value = ''
    invalidateCourseAndJobCaches(target?.id)
    onReload()
  }

  function onJobCreated(jobId: string) {
    createJobOpen.value = false
    jobActionNotice.value = 'Auftrag erstellt.'
    jobActionError.value = ''
    invalidateCourseAndJobCaches(jobId)
    onReload()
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
          p_request_id: safeRandomUuid(),
        },
        active.signal,
      )
      if (receipt !== target.id) throw new Error('unconfirmed')
      if (active.signal.aborted) return
      archiveTarget.value = undefined
      jobActionNotice.value = `„${target.title}“ wurde archiviert.`
      invalidateCourseAndJobCaches(target.id)
      onReload()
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

  return {
    canManageCommission,
    feeSummary,
    canDeleteJob,
    createJobOpen,
    directEditTarget,
    archiveTarget,
    deleteTarget,
    jobActionBusy,
    jobActionNotice,
    jobActionError,
    deletionCtx,
    invalidateCourseAndJobCaches,
    staffingStateFor,
    loadJobDetail,
    toggleStaffing,
    onStaffingChanged,
    openDirectEdit,
    openDeleteJob,
    onJobEdited,
    onJobDeleted,
    onJobCreated,
    confirmArchiveJob,
    resetStaffing,
    resetJobActions,
  }
}
