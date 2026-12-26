import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, nextTick, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import type { OfferDeliverySummary } from '~/components/organisms/JobOverview.vue'
import { useJobsBoard as useJobsBoardState } from '~/composables/useJobsBoard'
import { useLecturerDecisions } from '~/composables/useLecturerDecisions'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import { membershipCompanies } from '~/lib/company-contracts'
import { downloadCsv } from '~/lib/csv-export'
import { downloadDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { deletionAccess } from '~/lib/entity-removal'
import type { LibraryFile } from '~/lib/files'
import { readJobWaitlist, setJobWaitlist, type WaitlistEntry } from '~/lib/job-insights'
import {
  cancelReplacement,
  claimReplacement,
  loadReplacementBoard,
  openReplacement,
  replacementClaimMessage,
  searchReplacementCandidates,
  type ReplacementCandidate,
  type ReplacementOffer,
  type ReplacementRequestInput,
} from '~/lib/job-replacements'
import { jobCustomer, jobMode, jobStatus, jobTime, type JobCard } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries } from '~/lib/query-client'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'
import { scopedRpc } from '~/lib/scoped-rpc'
import { hasJobStaffRole, hasTeachingRole } from '../../../shared/auth/internal-capabilities'

const offerDeliverySchema = z
  .object({
    mode: z.string().nullable().optional(),
    locations: z
      .array(z.object({ city: z.string().nullable().optional(), country: z.string().nullable().optional() }))
      .optional(),
  })
  .nullable()

const duplicateLifecycleSchema = z.object({
  version: z.int().nonnegative(),
  can_duplicate: z.boolean().optional(),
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

function bookmarkStorageKey(userId: string) {
  return `luminovia:job-bookmarks:v1:${encodeURIComponent(userId)}`
}

export function useJobsBoard() {
  const config = useRuntimeConfig().public
  const portal = usePortal()
  const { session: authSession } = usePortalAuth()
  const route = useRoute()
  const router = useRouter()

  const deletionOpen = ref(false)
  const deletionAbort = new AbortController()
  onScopeDispose(() => deletionAbort.abort())
  const deletionCtx = computed(() =>
    portal && authSession.value
      ? { client: portal, session: authSession.value, signal: deletionAbort.signal }
      : undefined,
  )

  const {
    permissions,
    capabilities,
    sessionRoles: roles,
    sessionRolesLoaded: rolesLoaded,
    selected,
    inspectorOpen,
    search,
    history,
    filters,
    invalidRange,
    items,
    cursor,
    loading,
    refreshing,
    failure,
    detail,
    detailError,
    refresh,
    review,
    reviewError,
    agreed,
    busy,
    notice,
    select,
    load,
    restore,
    reload,
    staffingChanged,
    released,
    resetFilters,
    toggleHistory,
    accept,
  } = useJobsBoardState()

  const personalHubOpen = ref(false)
  const highlightedSubstitutionId = computed(() =>
    typeof route.query.substitution === 'string' ? route.query.substitution.trim() : '',
  )
  const replacementsOpen = ref(
    route.query.view === 'replacements' || Boolean(highlightedSubstitutionId.value),
  )
  const replacementNotice = ref('')
  const replacementAlert = ref('')
  const replacementCandidates = shallowRef<ReplacementCandidate[]>([])
  const candidatesBusy = ref(false)
  const candidatesSearched = ref(false)

  watch([() => route.query.view, highlightedSubstitutionId], ([value, subId]) => {
    if (value === 'replacements' || subId) replacementsOpen.value = true
  })

  const {
    data: replacementData,
    state: replacementState,
    error: replacementError,
    busy: replacementBusy,
    retry: replacementRetry,
    run: runReplacement,
  } = useScopedAction(
    () => (replacementsOpen.value ? 'replacements' : undefined),
    (rpc) => loadReplacementBoard(rpc),
  )

  const highlightedOffer = computed(() =>
    highlightedSubstitutionId.value
      ? (replacementData.value?.offers ?? []).find(
          (offer) =>
            offer.id === highlightedSubstitutionId.value || offer.job_id === highlightedSubstitutionId.value,
        )
      : undefined,
  )

  function clearHighlightedSubstitution() {
    if (route.query.substitution !== undefined) {
      void router.replace({ query: { ...route.query, substitution: undefined } })
    }
  }

  function toggleReplacements(open: boolean) {
    replacementsOpen.value = open
    replacementNotice.value = ''
    replacementAlert.value = ''
    if (!open) {
      replacementCandidates.value = []
      candidatesSearched.value = false
    }
    const nextView = open ? 'replacements' : undefined
    if (route.query.view !== nextView) {
      void router.replace({ query: { ...route.query, view: nextView } })
    }
  }

  function refreshReplacements() {
    replacementNotice.value = ''
    replacementAlert.value = ''
    replacementRetry.value++
  }

  function lookupCandidates(claimId: string, term: string) {
    if (candidatesBusy.value) return
    candidatesBusy.value = true
    candidatesSearched.value = false
    replacementAlert.value = ''
    replacementCandidates.value = []
    void runReplacement(
      (rpc) => searchReplacementCandidates(rpc, claimId, term),
      (rows) => {
        replacementCandidates.value = rows
        candidatesSearched.value = true
      },
    ).finally(() => {
      candidatesBusy.value = false
    })
  }

  function submitReplacementRequest(payload: ReplacementRequestInput) {
    replacementNotice.value = ''
    replacementAlert.value = ''
    void runReplacement(
      (rpc, _current, key) => openReplacement(rpc, payload, key),
      () => {
        replacementNotice.value = 'Vertretungsanfrage veröffentlicht.'
        replacementCandidates.value = []
        candidatesSearched.value = false
        replacementRetry.value++
      },
    )
  }

  function acceptReplacement(offer: ReplacementOffer) {
    replacementNotice.value = ''
    replacementAlert.value = ''
    void runReplacement(
      (rpc, _current, key) => claimReplacement(rpc, offer, key),
      (result) => {
        const text = replacementClaimMessage(result.status)
        if (result.status === 'confirmed' || result.status === 'already_assigned') {
          replacementNotice.value = text
          invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:')
          reload()
        } else {
          replacementAlert.value = text
        }
        replacementRetry.value++
      },
    )
  }

  function withdrawReplacement(offer: ReplacementOffer) {
    replacementNotice.value = ''
    replacementAlert.value = ''
    void runReplacement(
      (rpc, _current, key) => cancelReplacement(rpc, offer, key),
      () => {
        replacementNotice.value = 'Vertretungsangebot zurückgezogen.'
        replacementRetry.value++
      },
    )
  }

  const bookmarkedIds = shallowRef<ReadonlySet<string>>(new Set())
  const onlyBookmarked = ref(false)

  function loadBookmarks(userId: string | undefined) {
    if (!userId || typeof window === 'undefined') {
      bookmarkedIds.value = new Set()
      return
    }
    try {
      const raw = window.localStorage.getItem(bookmarkStorageKey(userId))
      const parsed = raw ? (JSON.parse(raw) as unknown) : []
      bookmarkedIds.value = new Set(
        Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === 'string') : [],
      )
    } catch {
      bookmarkedIds.value = new Set()
    }
  }

  function toggleBookmark(job: JobCard) {
    const userId = authSession.value?.user.id
    const next = new Set(bookmarkedIds.value)
    if (next.has(job.id)) next.delete(job.id)
    else next.add(job.id)
    bookmarkedIds.value = next
    if (userId && typeof window !== 'undefined') {
      try {
        window.localStorage.setItem(bookmarkStorageKey(userId), JSON.stringify([...next].slice(0, 200)))
      } catch {
        // Ignore storage quota or privacy-mode errors.
      }
    }
  }

  watch(
    () => authSession.value?.user.id,
    (userId, previousUserId) => {
      onlyBookmarked.value = false
      loadBookmarks(userId)
      if (previousUserId !== undefined && userId !== previousUserId) {
        duplicateNotice.value = ''
        duplicateError.value = ''
      }
    },
    { immediate: true },
  )

  const displayedItems = computed(() =>
    onlyBookmarked.value ? items.value.filter((row) => bookmarkedIds.value.has(row.id)) : items.value,
  )

  const offerDelivery = shallowRef<OfferDeliverySummary | null | undefined>(undefined)
  const offerDeliveryLoading = ref(false)
  const offerDeliveryError = ref(false)
  let deliveryAbort: AbortController | undefined

  async function loadOfferDelivery(jobId: string) {
    if (!portal || !authSession.value || offerDeliveryLoading.value) return
    deliveryAbort?.abort()
    const controller = new AbortController()
    deliveryAbort = controller
    offerDeliveryLoading.value = true
    offerDeliveryError.value = false
    try {
      const raw = await sessionRequest(
        portal,
        authSession.value,
        'training_offer_delivery',
        { p_job_id: jobId },
        controller.signal,
      )
      if (controller.signal.aborted) return
      offerDelivery.value = offerDeliverySchema.parse(raw)
    } catch {
      if (!controller.signal.aborted) offerDeliveryError.value = true
    } finally {
      if (deliveryAbort === controller) {
        deliveryAbort = undefined
        offerDeliveryLoading.value = false
      }
    }
  }

  const editOpen = ref(false)
  const archiveOpen = ref(false)
  const archiving = ref(false)
  const archiveError = ref('')
  const canDeleteJob = ref(false)
  const duplicating = ref(false)
  const duplicateNotice = ref('')
  const duplicateError = ref('')
  let duplicateAbort: AbortController | undefined
  let archiveAbort: AbortController | undefined
  let accessAbort: AbortController | undefined

  const canEditJob = computed(
    () =>
      Boolean(detail.value) &&
      permissions.value.includes('jobs.manage') &&
      !detail.value?.dispatch_only &&
      detail.value?.status !== 'archived',
  )
  const canArchiveJob = computed(
    () =>
      Boolean(detail.value) &&
      permissions.value.includes('jobs.manage') &&
      !detail.value?.dispatch_only &&
      detail.value?.confirmed_count === 0 &&
      detail.value?.status !== 'archived',
  )
  const isNonTeachingManager = computed(
    () => permissions.value.includes('jobs.manage') && rolesLoaded.value && !hasTeachingRole(roles.value),
  )
  const showAcceptanceAside = computed(() => {
    const job = detail.value
    if (!job || job.dispatch_only) return false
    if (review.value?.state === 'accepted') return true
    if (isNonTeachingManager.value) return false
    if (rolesLoaded.value && !hasTeachingRole(roles.value) && review.value?.state === 'restricted') {
      return false
    }
    return true
  })

  watch(
    [
      () => Boolean(detail.value),
      () => permissions.value.includes('jobs.manage'),
      () => capabilities.value?.edition === 'internal',
      () => authSession.value?.user.id,
    ],
    async ([hasDetail, canManage, isInternal]) => {
      accessAbort?.abort()
      accessAbort = undefined
      canDeleteJob.value = false
      if (!hasDetail || !canManage || !isInternal || !deletionCtx.value) return
      const controller = new AbortController()
      accessAbort = controller
      const signal = abortSignalAny([deletionAbort.signal, controller.signal])
      try {
        const access = await deletionAccess({ ...deletionCtx.value, signal })
        if (!signal.aborted) canDeleteJob.value = access.kinds.includes('job')
      } catch {
        if (!signal.aborted) canDeleteJob.value = false
      }
    },
    { immediate: true },
  )

  function onJobEdited() {
    duplicateNotice.value = 'Auftrag gespeichert.'
    duplicateError.value = ''
    invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:', 'course-')
    reload()
  }

  async function confirmArchiveJob() {
    const job = detail.value
    const currentSession = authSession.value
    if (!portal || !currentSession || !job || !canArchiveJob.value || archiving.value) return
    archiveAbort?.abort()
    const controller = new AbortController()
    archiveAbort = controller
    archiving.value = true
    archiveError.value = ''
    duplicateNotice.value = ''
    duplicateError.value = ''
    try {
      const rawLifecycle = await sessionRequest(
        portal,
        currentSession,
        'job_lifecycle',
        { p_job_id: job.id },
        controller.signal,
      )
      const lifecycle = duplicateLifecycleSchema.parse(rawLifecycle)
      const receipt = await sessionRequest(
        portal,
        currentSession,
        'manage_job_offer',
        {
          p_job_id: job.id,
          p_expected_version: lifecycle.version,
          p_action: 'archived',
          p_payload: {},
          p_request_id: safeRandomUuid(),
        },
        controller.signal,
      )
      if (receipt !== job.id) throw new Error('archive_conflict')
      if (controller.signal.aborted) return
      archiveOpen.value = false
      duplicateNotice.value = 'Auftrag archiviert.'
      invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:', 'course-')
      reload()
    } catch {
      if (!controller.signal.aborted) {
        archiveError.value = 'Auftrag konnte nicht archiviert werden. Bitte Stand neu laden.'
      }
    } finally {
      if (archiveAbort === controller) {
        archiveAbort = undefined
        archiving.value = false
      }
    }
  }

  async function duplicateCurrentJob() {
    const job = detail.value
    const currentSession = authSession.value
    if (!portal || !currentSession || !job || !permissions.value.includes('jobs.manage') || duplicating.value)
      return
    duplicateAbort?.abort()
    const controller = new AbortController()
    duplicateAbort = controller
    duplicating.value = true
    duplicateNotice.value = ''
    duplicateError.value = ''
    try {
      const rawLifecycle = await sessionRequest(
        portal,
        currentSession,
        'job_lifecycle',
        { p_job_id: job.id },
        controller.signal,
      )
      const lifecycle = duplicateLifecycleSchema.parse(rawLifecycle)
      if (lifecycle.can_duplicate === false) {
        duplicateError.value = 'Dieser Auftrag kann derzeit nicht dupliziert werden.'
        return
      }
      const receipt = await sessionRequest(
        portal,
        currentSession,
        'manage_job_offer',
        {
          p_job_id: job.id,
          p_expected_version: lifecycle.version,
          p_action: 'duplicate',
          p_payload: {},
          p_request_id: safeRandomUuid(),
        },
        controller.signal,
      )
      const nextId = z.uuid().parse(receipt)
      if (nextId === job.id) throw new Error('duplicate_conflict')
      if (controller.signal.aborted) return
      invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:', 'course-')
      duplicateNotice.value = 'Auftrag dupliziert.'
      void load()
      select(nextId)
    } catch {
      if (!controller.signal.aborted) duplicateError.value = 'Auftrag konnte nicht dupliziert werden.'
    } finally {
      if (duplicateAbort === controller) {
        duplicateAbort = undefined
        duplicating.value = false
      }
    }
  }

  function openFromHub(id: string) {
    personalHubOpen.value = false
    select(id)
  }

  const isCompanyViewer = computed(
    () =>
      !permissions.value.includes('jobs.manage') &&
      rolesLoaded.value &&
      roles.value.includes('client') &&
      !hasJobStaffRole(roles.value),
  )
  const companyOrgId = ref<string>()
  let companyAbort: AbortController | undefined

  watch(
    [
      isCompanyViewer,
      () => detail.value?.id,
      () => detail.value?.customer_name,
      () => authSession.value?.user.id,
    ],
    async ([company, jobId, customerName]) => {
      companyAbort?.abort()
      companyAbort = undefined
      companyOrgId.value = undefined
      if (!company || !jobId || !portal || !authSession.value) return
      const controller = new AbortController()
      companyAbort = controller
      try {
        const companies = await membershipCompanies({
          client: portal,
          session: authSession.value,
          permissions: permissions.value,
          signal: controller.signal,
        })
        if (controller.signal.aborted) return
        const matching = customerName ? companies.filter((row) => row.name === customerName) : companies
        companyOrgId.value =
          matching.length === 1 ? matching[0]?.id : companies.length === 1 ? companies[0]?.id : undefined
      } catch {
        // Leave companyOrgId unset; rejection still works with fallback notice.
      }
    },
    { immediate: true },
  )

  onScopeDispose(() => {
    companyAbort?.abort()
    deliveryAbort?.abort()
    duplicateAbort?.abort()
    archiveAbort?.abort()
    accessAbort?.abort()
  })

  const {
    stateFor: decisionStateFor,
    load: loadDecisions,
    decide: submitDecision,
    undo: undoRejection,
  } = useLecturerDecisions(
    () => detail.value?.id,
    () => companyOrgId.value,
    () => reload(),
  )

  const filesOpen = ref(false)
  const jobFiles = shallowRef<LibraryFile[]>([])
  const filesLoading = ref(false)
  const filesError = ref('')
  const filesNotice = ref('')
  const uploadScope = ref<'job_before' | 'job_after'>('job_before')
  const uploadFile = shallowRef<File>()
  const uploadBusy = ref(false)
  let uploadKey = ''
  let filesAbort: AbortController | undefined
  let uploadAbort: AbortController | undefined
  let downloadAbort: AbortController | undefined

  function resetJobFiles() {
    filesAbort?.abort()
    uploadAbort?.abort()
    downloadAbort?.abort()
    deliveryAbort?.abort()
    archiveAbort?.abort()
    filesAbort = undefined
    uploadAbort = undefined
    downloadAbort = undefined
    deliveryAbort = undefined
    archiveAbort = undefined
    editOpen.value = false
    archiveOpen.value = false
    archiving.value = false
    archiveError.value = ''
    deletionOpen.value = false
    offerDelivery.value = undefined
    offerDeliveryLoading.value = false
    offerDeliveryError.value = false
    duplicateError.value = ''
    filesOpen.value = false
    jobFiles.value = []
    filesLoading.value = false
    filesError.value = ''
    filesNotice.value = ''
    uploadFile.value = undefined
    uploadBusy.value = false
    uploadKey = ''
  }

  watch([() => detail.value?.id, () => authSession.value?.user.id], resetJobFiles)
  onScopeDispose(resetJobFiles)

  function onJobDeleted() {
    deletionOpen.value = false
    invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:', 'course-')
    select()
    void load()
  }

  async function loadJobFiles(jobId: string) {
    if (!portal || !authSession.value) return
    filesAbort?.abort()
    const controller = new AbortController()
    filesAbort = controller
    filesLoading.value = true
    filesError.value = ''
    try {
      const raw = await scopedRpc(
        {
          client: portal,
          session: authSession.value,
          permissions: permissions.value,
          signal: controller.signal,
        },
        'document_discovery',
        {
          p_search: '',
          p_tag: '',
          p_folder: null,
          p_owner: null,
          p_kind: '',
          p_job: jobId,
          p_before_at: null,
          p_before_id: null,
          p_limit: 40,
        },
      )
      if (controller.signal.aborted) return
      jobFiles.value = jobDocumentsPageSchema.parse(raw).items
    } catch {
      if (!controller.signal.aborted) filesError.value = 'Auftragsdateien konnten nicht geladen werden.'
    } finally {
      if (!controller.signal.aborted) filesLoading.value = false
    }
  }

  function toggleJobFiles(open: boolean) {
    filesOpen.value = open
    if (open && detail.value) void loadJobFiles(detail.value.id)
  }

  async function downloadJobFile(item: LibraryFile) {
    if (!portal || !authSession.value) return
    filesError.value = ''
    if (item.status !== 'clean' || !item.current_version_id) {
      filesError.value = 'Diese Datei wird noch geprüft und steht noch nicht zum Download bereit.'
      return
    }
    downloadAbort?.abort()
    const controller = new AbortController()
    downloadAbort = controller
    try {
      await downloadDocument({
        client: portal,
        session: authSession.value,
        config,
        signal: controller.signal,
        documentId: item.id,
        expectedVersionId: item.current_version_id,
      })
    } catch {
      if (!controller.signal.aborted) filesError.value = 'Datei konnte nicht heruntergeladen werden.'
    }
  }

  function selectUploadFile(file: File) {
    uploadKey = safeRandomUuid()
    uploadFile.value = file
    filesError.value = ''
    filesNotice.value = ''
  }

  async function submitJobFile(jobId: string) {
    const file = uploadFile.value
    if (!portal || !authSession.value || !file || uploadBusy.value) return
    uploadAbort?.abort()
    const controller = new AbortController()
    uploadAbort = controller
    uploadBusy.value = true
    filesError.value = ''
    filesNotice.value = ''
    try {
      await uploadDocument(
        portal,
        authSession.value,
        config,
        { scope: uploadScope.value, kind: 'material', jobId },
        file,
        uploadKey || safeRandomUuid(),
        controller.signal,
      )
      if (controller.signal.aborted) return
      uploadFile.value = undefined
      uploadKey = ''
      filesNotice.value = 'Datei hochgeladen.'
      void loadJobFiles(jobId)
    } catch (error) {
      if (!controller.signal.aborted) filesError.value = uploadFailure(error)
    } finally {
      if (!controller.signal.aborted) uploadBusy.value = false
    }
  }

  function exportJobsCsv() {
    const exportRows = displayedItems.value
    if (!exportRows.length) return
    downloadCsv(
      'luminovia-auftraege.csv',
      [
        'Titel',
        'Unternehmen',
        'Status',
        'Modus',
        'Ort',
        'Start',
        'Termine',
        'Betrag',
        'Währung',
        'Auftrags-ID',
      ],
      exportRows.map((row) => [
        row.title,
        jobCustomer(row),
        jobStatus[row.status],
        jobMode(row),
        row.location,
        row.first_starts_at ? jobTime(row.time_zone, row.first_starts_at) : '',
        row.session_count,
        row.total_amount ?? '',
        row.currency,
        row.id,
      ]),
    )
  }

  let listScroll = 0
  watch(inspectorOpen, (open, wasOpen) => {
    if (typeof window === 'undefined' || open === wasOpen) return
    if (open) listScroll = window.scrollY
    const top = open ? 0 : listScroll
    void nextTick(() => window.scrollTo({ top }))
  })

  const waitlist = shallowRef<WaitlistEntry | null>(null)
  const waitlistBusy = ref(false)
  const waitlistNotice = ref('')
  let waitlistAbort: AbortController | undefined

  watch(
    [
      () => detail.value?.id,
      () => Boolean(detail.value?.dispatch_only),
      () => review.value?.state,
      () => capabilities.value?.edition === 'internal',
      () => authSession.value?.user.id,
      () => refresh.value,
      showAcceptanceAside,
    ],
    async ([jobId, dispatchOnly, reviewState, isInternal, , , showAside]) => {
      waitlistAbort?.abort()
      waitlistAbort = undefined
      waitlistNotice.value = ''
      if (
        !jobId ||
        dispatchOnly ||
        !isInternal ||
        !showAside ||
        !reviewState ||
        reviewState === 'accepted' ||
        !rolesLoaded.value ||
        !hasTeachingRole(roles.value) ||
        !portal ||
        !authSession.value
      ) {
        waitlist.value = null
        return
      }
      const controller = new AbortController()
      waitlistAbort = controller
      try {
        const entry = await readJobWaitlist(
          { client: portal, session: authSession.value, signal: controller.signal },
          jobId,
          true,
        )
        if (!controller.signal.aborted) waitlist.value = entry
      } catch {
        if (!controller.signal.aborted) waitlist.value = null
      } finally {
        if (waitlistAbort === controller) waitlistAbort = undefined
      }
    },
    { immediate: true },
  )

  async function updateWaitlist(join: boolean) {
    const job = detail.value
    const currentSession = authSession.value
    if (!portal || !currentSession || !job || waitlistBusy.value) return
    waitlistAbort?.abort()
    const controller = new AbortController()
    waitlistAbort = controller
    waitlistBusy.value = true
    waitlistNotice.value = ''
    try {
      const updated = await setJobWaitlist(
        { client: portal, session: currentSession, signal: controller.signal },
        job.id,
        join,
      )
      if (controller.signal.aborted) return
      waitlist.value = updated
      waitlistNotice.value = updated.joined
        ? 'Sie stehen jetzt auf der Warteliste für diesen Auftrag.'
        : 'Sie haben die Warteliste verlassen.'
    } catch {
      if (!controller.signal.aborted) {
        waitlistNotice.value = 'Warteliste konnte nicht aktualisiert werden.'
      }
    } finally {
      if (waitlistAbort === controller) waitlistAbort = undefined
      if (!controller.signal.aborted) waitlistBusy.value = false
    }
  }

  function joinWaitlist() {
    void updateWaitlist(true)
  }

  function leaveWaitlist() {
    void updateWaitlist(false)
  }

  onScopeDispose(() => {
    waitlistAbort?.abort()
  })

  return {
    permissions,
    capabilities,
    selected,
    inspectorOpen,
    search,
    history,
    filters,
    invalidRange,
    items,
    displayedItems,
    cursor,
    loading,
    refreshing,
    failure,
    detail,
    detailError,
    refresh,
    review,
    reviewError,
    agreed,
    busy,
    notice,
    select,
    load,
    restore,
    reload,
    staffingChanged,
    released,
    resetFilters,
    toggleHistory,
    accept,
    personalHubOpen,
    openFromHub,
    highlightedSubstitutionId,
    highlightedOffer,
    clearHighlightedSubstitution,
    replacementsOpen,
    replacementData,
    replacementState,
    replacementError,
    replacementAlert,
    replacementBusy,
    replacementNotice,
    replacementCandidates,
    candidatesBusy,
    candidatesSearched,
    toggleReplacements,
    refreshReplacements,
    lookupCandidates,
    submitReplacementRequest,
    acceptReplacement,
    withdrawReplacement,
    waitlist,
    waitlistBusy,
    waitlistNotice,
    joinWaitlist,
    leaveWaitlist,
    bookmarkedIds,
    onlyBookmarked,
    toggleBookmark,
    offerDelivery,
    offerDeliveryLoading,
    offerDeliveryError,
    loadOfferDelivery,
    editOpen,
    archiveOpen,
    archiving,
    archiveError,
    deletionOpen,
    deletionCtx,
    canDeleteJob,
    canEditJob,
    canArchiveJob,
    showAcceptanceAside,
    duplicating,
    duplicateNotice,
    duplicateError,
    onJobEdited,
    confirmArchiveJob,
    duplicateCurrentJob,
    onJobDeleted,
    isCompanyViewer,
    decisionStateFor,
    loadDecisions,
    submitDecision,
    undoRejection,
    filesOpen,
    jobFiles,
    filesLoading,
    filesError,
    filesNotice,
    uploadScope,
    uploadFile,
    uploadBusy,
    toggleJobFiles,
    downloadJobFile,
    selectUploadFile,
    submitJobFile,
    exportJobsCsv,
  }
}
