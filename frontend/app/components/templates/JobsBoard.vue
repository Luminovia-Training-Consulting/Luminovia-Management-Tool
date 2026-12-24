<script setup lang="ts">
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import {
  Archive,
  ArrowLeft,
  Bookmark,
  Copy,
  Download,
  FolderOpen,
  Pencil,
  Sparkles,
  Trash2,
} from 'lucide-vue-next'
import { computed, defineAsyncComponent, nextTick, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileList from '~/components/organisms/FileList.vue'
import JobAcceptance from '~/components/organisms/JobAcceptance.vue'
import JobBoardCard from '~/components/organisms/JobBoardCard.vue'
import JobOverview, { type OfferDeliverySummary } from '~/components/organisms/JobOverview.vue'
const JobReplacementPanel = defineAsyncComponent(
  () => import('~/components/organisms/JobReplacementPanel.vue'),
)
import JobSearchBar from '~/components/organisms/JobSearchBar.vue'
const CompanyLecturerDecisionsList = defineAsyncComponent(
  () => import('~/components/organisms/CompanyLecturerDecisionsList.vue'),
)
const JobBriefing = defineAsyncComponent(() => import('~/components/templates/JobBriefing.vue'))
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const JobLinks = defineAsyncComponent(() => import('~/components/templates/JobLinks.vue'))
const JobPublication = defineAsyncComponent(() => import('~/components/templates/JobPublication.vue'))
const JobRequirements = defineAsyncComponent(() => import('~/components/templates/JobRequirements.vue'))
const JobsPersonalHub = defineAsyncComponent(() => import('~/components/templates/JobsPersonalHub.vue'))
const JobSickDay = defineAsyncComponent(() => import('~/components/templates/JobSickDay.vue'))
const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobViews = defineAsyncComponent(() => import('~/components/templates/JobViews.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import { useJobsBoard } from '~/composables/useJobsBoard'
import { useLecturerDecisions } from '~/composables/useLecturerDecisions'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import { membershipCompanies } from '~/lib/company-contracts'
import { downloadCsv } from '~/lib/csv-export'
import { downloadDocument } from '~/lib/document-download'
import { acceptedFiles, uploadDocument, uploadFailure } from '~/lib/document-upload'
import { deletionAccess } from '~/lib/entity-removal'
import { scopes, type LibraryFile } from '~/lib/files'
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

const config = useRuntimeConfig().public
const portal = usePortal()
const { session: authSession } = usePortalAuth()
const deletionOpen = ref(false)
const deletionAbort = new AbortController()
onScopeDispose(() => deletionAbort.abort())
const deletionCtx = computed(() =>
  portal && authSession.value
    ? { client: portal, session: authSession.value, signal: deletionAbort.signal }
    : undefined,
)
const route = useRoute()
const router = useRouter()
const personalHubOpen = ref(false)
const replacementsOpen = ref(route.query.view === 'replacements')
const replacementNotice = ref('')
const replacementAlert = ref('')
const replacementCandidates = shallowRef<ReplacementCandidate[]>([])
const candidatesBusy = ref(false)
const candidatesSearched = ref(false)

watch(
  () => route.query.view,
  (value) => {
    if (value === 'replacements') replacementsOpen.value = true
  },
)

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
} = useJobsBoard()

const bookmarkedIds = shallowRef<ReadonlySet<string>>(new Set())
const onlyBookmarked = ref(false)
function bookmarkStorageKey(userId: string) {
  return `luminovia:job-bookmarks:v1:${encodeURIComponent(userId)}`
}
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
  (userId) => {
    onlyBookmarked.value = false
    loadBookmarks(userId)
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
    const signal = AbortSignal.any([deletionAbort.signal, controller.signal])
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
        p_request_id: crypto.randomUUID(),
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
        p_request_id: crypto.randomUUID(),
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

const emptySelection: ReadonlySet<string> = new Set()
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
  duplicateNotice.value = ''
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
  uploadKey = crypto.randomUUID()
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
      uploadKey || crypto.randomUUID(),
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
    items.value.map((row) => [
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
</script>

<template>
  <div class="grid min-w-0 gap-6">
    <section v-show="!inspectorOpen" class="grid min-w-0 gap-5" aria-label="Auftragsübersicht">
      <JobSearchBar
        v-model:search="search"
        v-model:filters="filters"
        :history="history"
        :invalid="invalidRange"
        @submit="load()"
        @toggle-history="toggleHistory"
        @reset="resetFilters"
      />
      <JobViews
        v-model="filters"
        :invalid="invalidRange"
        :search="search"
        :history="history"
        @apply="restore"
      />
      <div class="flex flex-wrap items-center justify-end gap-2">
        <Button
          v-if="bookmarkedIds.size || onlyBookmarked"
          type="button"
          :variant="onlyBookmarked ? 'tinted' : 'outline'"
          size="sm"
          shape="pill"
          :aria-pressed="onlyBookmarked"
          @click="onlyBookmarked = !onlyBookmarked"
        >
          <Bookmark aria-hidden="true" />
          Nur gemerkte ({{ bookmarkedIds.size }})
        </Button>
        <Button
          type="button"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="!items.length"
          @click="exportJobsCsv"
        >
          <Download aria-hidden="true" />
          CSV-Export
        </Button>
        <Button
          v-if="capabilities?.edition === 'internal'"
          type="button"
          variant="outline"
          size="sm"
          shape="pill"
          class="border-primary/30 bg-primary/5 text-primary hover:bg-primary/10"
          @click="personalHubOpen = true"
        >
          <Sparkles aria-hidden="true" />
          Empfehlungen & Favoriten
        </Button>
      </div>
      <JobReplacementPanel
        :open="replacementsOpen"
        :offers="replacementData?.offers ?? []"
        :assignments="replacementData?.assignments ?? []"
        :candidates="replacementCandidates"
        :candidates-busy="candidatesBusy"
        :candidates-searched="candidatesSearched"
        :state="replacementState"
        :loaded="!!replacementData"
        :busy="replacementBusy"
        :notice="replacementNotice"
        :error="replacementError || replacementAlert"
        @toggle="toggleReplacements"
        @retry="refreshReplacements"
        @refresh="refreshReplacements"
        @search-candidates="lookupCandidates"
        @request="submitReplacementRequest"
        @claim="acceptReplacement"
        @cancel="withdrawReplacement"
      />
      <JobBoardCard
        :history="history"
        :items="displayedItems"
        :selected="selected"
        :loading="loading"
        :refreshing="refreshing"
        :failure="failure"
        :cursor="onlyBookmarked ? null : cursor"
        :bookmarked-ids="bookmarkedIds"
        show-bookmarks
        @select="select"
        @retry="load()"
        @load-more="load(true)"
        @toggle-bookmark="toggleBookmark"
      />
    </section>
    <article
      v-if="inspectorOpen"
      class="mx-auto grid w-full max-w-6xl min-w-0 gap-5"
      :aria-label="detail?.title || 'Auftragsdetails'"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <Button variant="ghost" class="-ml-2 rounded-full text-muted-foreground" @click="select()">
          <ArrowLeft aria-hidden="true" />
          Zurück zur Übersicht
        </Button>
        <div v-if="detail && permissions.includes('jobs.manage')" class="flex flex-wrap items-center gap-2">
          <Button v-if="canEditJob" variant="outline" size="sm" shape="pill" @click="editOpen = true">
            <Pencil class="size-3.5" aria-hidden="true" />
            Bearbeiten
          </Button>
          <Button
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="duplicating"
            @click="duplicateCurrentJob"
          >
            <Copy class="size-3.5" aria-hidden="true" />
            {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
          </Button>
          <Button
            v-if="canArchiveJob"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="archiving"
            @click="archiveOpen = true"
          >
            <Archive class="size-3.5" aria-hidden="true" />
            Archivieren
          </Button>
          <Button
            v-if="canDeleteJob && deletionCtx"
            variant="outline"
            size="sm"
            shape="pill"
            class="text-danger hover:border-danger/60 hover:bg-danger/10"
            @click="deletionOpen = true"
          >
            <Trash2 class="size-3.5" aria-hidden="true" />
            Auftrag löschen
          </Button>
        </div>
      </div>
      <Alert v-if="duplicateNotice" tone="success">{{ duplicateNotice }}</Alert>
      <Alert v-if="duplicateError" tone="destructive">{{ duplicateError }}</Alert>
      <template v-if="detail">
        <JobDirectEditDialog
          v-if="editOpen"
          :open="editOpen"
          :job-id="detail.id"
          :job-title="detail.title"
          :company-internal="detail.company_internal"
          @update:open="editOpen = $event"
          @saved="onJobEdited"
        />
        <Dialog
          :open="archiveOpen"
          title="Auftrag archivieren"
          :description="detail.title"
          @update:open="!$event && !archiving && (archiveOpen = false)"
        >
          <div class="grid gap-3 text-sm">
            <p>
              Dieser ungebuchte Auftrag wird archiviert und ist danach nicht mehr im aktiven Auftragsangebot
              sichtbar.
            </p>
            <Alert v-if="archiveError" tone="destructive">{{ archiveError }}</Alert>
          </div>
          <template #footer>
            <div class="flex flex-wrap justify-end gap-2">
              <Button variant="outline" :disabled="archiving" @click="archiveOpen = false">Abbrechen</Button>
              <Button :disabled="archiving" @click="confirmArchiveJob">
                {{ archiving ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
              </Button>
            </div>
          </template>
        </Dialog>
        <PermanentDeletionDialog
          v-if="deletionOpen && deletionCtx"
          :open="deletionOpen"
          :ctx="deletionCtx"
          kind="job"
          :target-id="detail.id"
          :target-label="detail.title || 'Auftrag'"
          @update:open="deletionOpen = $event"
          @deleted="onJobDeleted"
        />
        <header
          class="grid gap-4 rounded-3xl border border-hairline/90 bg-linear-to-br from-primary/15 via-card to-card p-6 shadow-xs sm:p-8"
        >
          <div class="flex flex-wrap items-center gap-2">
            <Badge
              :variant="detail.status === 'published' ? 'success' : 'secondary'"
              class="rounded-full px-3"
              >{{ jobStatus[detail.status] }}</Badge
            >
            <Badge v-if="detail.company_internal" variant="secondary" class="rounded-full px-3">Intern</Badge>
            <Badge variant="outline" class="rounded-full px-3">{{ jobMode(detail) }}</Badge>
          </div>
          <h2 class="font-display text-2xl leading-tight font-bold tracking-tight wrap-anywhere sm:text-3xl">
            {{ detail.title }}
          </h2>
          <p v-if="jobCustomer(detail)" class="text-sm text-muted-foreground wrap-anywhere">
            Unternehmen: {{ jobCustomer(detail) }}
          </p>
        </header>
        <div
          :class="
            showAcceptanceAside
              ? 'grid min-w-0 items-start gap-5 xl:grid-cols-[minmax(0,1fr)_minmax(18rem,22rem)]'
              : 'grid min-w-0 items-start gap-5'
          "
        >
          <JobOverview
            :class="showAcceptanceAside ? 'xl:col-start-1' : undefined"
            :job="detail"
            :allocation="review?.state === 'accepted' ? review.allocation : undefined"
            :verified="!!review || !!detail.dispatch_only"
            :delivery="offerDelivery"
            :delivery-loading="offerDeliveryLoading"
            :delivery-error="offerDeliveryError"
            @load-delivery="loadOfferDelivery(detail.id)"
          />
          <aside
            v-if="showAcceptanceAside"
            class="grid min-w-0 gap-5 xl:sticky xl:top-24 xl:col-start-2 xl:row-span-2 xl:row-start-1 xl:max-h-[calc(100dvh-7rem)] xl:overflow-y-auto"
            aria-label="Annahme"
          >
            <JobAcceptance
              v-if="review"
              v-model="agreed"
              :version="detail.terms_version"
              :review="review"
              :notice="notice"
              :busy="busy"
              @accept="accept"
              @retry="refresh++"
            />
            <AsyncState v-else :state="reviewError ?? 'loading'" @retry="refresh++" />
          </aside>
          <Card
            accent="slate"
            :class="['grid min-w-0 gap-3 rounded-2xl', showAcceptanceAside && 'xl:col-start-1']"
            aria-label="Weitere Bereiche"
          >
            <h3 class="font-display text-lg font-bold tracking-tight">Weitere Bereiche</h3>
            <JobStaffing :key="detail.id" :job="detail" @changed="staffingChanged" />
            <template v-if="!detail.dispatch_only">
              <CompanyLecturerDecisionsList
                v-if="isCompanyViewer"
                :key="detail.id"
                :decisions="decisionStateFor(detail.id).decisions"
                :rejected="decisionStateFor(detail.id).rejected"
                :loading="decisionStateFor(detail.id).loading"
                :busy="decisionStateFor(detail.id).busy"
                :error="decisionStateFor(detail.id).error"
                :notice="decisionStateFor(detail.id).notice"
                :can-block="true"
                @load="loadDecisions(detail.id)"
                @decide="
                  (claimId, decision, options) =>
                    detail && submitDecision(detail.id, claimId, decision, options)
                "
                @release="(claimId) => detail && undoRejection(detail.id, claimId)"
              />
              <Disclosure
                :open="filesOpen"
                label="Auftragsdateien"
                class="rounded-lg text-sm"
                content-class="grid gap-3 pt-2"
                @toggle="toggleJobFiles"
              >
                <template v-if="filesOpen">
                  <Alert v-if="filesNotice" tone="success">{{ filesNotice }}</Alert>
                  <Alert v-if="filesError" tone="destructive">{{ filesError }}</Alert>
                  <AsyncState v-if="filesLoading" state="loading" />
                  <FileList
                    v-else-if="jobFiles.length"
                    :rows="jobFiles"
                    :selecting="false"
                    :selection="emptySelection"
                    :batch-active="false"
                    @inspect="downloadJobFile"
                  />
                  <AsyncState v-else state="empty" message="Keine Auftragsdateien vorhanden." />
                  <div
                    v-if="permissions.includes('jobs.manage')"
                    class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3"
                  >
                    <label class="grid gap-1 text-xs font-medium text-muted-foreground">
                      Sichtbarkeit für neuen Upload
                      <Select v-model="uploadScope" :disabled="uploadBusy">
                        <option value="job_before">{{ scopes.job_before }}</option>
                        <option value="job_after">{{ scopes.job_after }}</option>
                      </Select>
                    </label>
                    <FilePicker
                      label="Auftragsdatei auswählen"
                      :accept="acceptedFiles"
                      :disabled="uploadBusy"
                      @select="selectUploadFile"
                    />
                    <div v-if="uploadFile" class="flex flex-wrap items-center justify-between gap-2 text-xs">
                      <span class="min-w-0 truncate font-medium">{{ uploadFile.name }}</span>
                      <Button size="sm" shape="pill" :disabled="uploadBusy" @click="submitJobFile(detail.id)">
                        {{ uploadBusy ? 'Wird hochgeladen …' : 'Hochladen' }}
                      </Button>
                    </div>
                  </div>
                  <Button variant="outline" size="sm" shape="pill" class="justify-self-start" as-child>
                    <RouterLink to="/files">
                      <FolderOpen class="size-4" aria-hidden="true" />
                      Dateibereich öffnen
                    </RouterLink>
                  </Button>
                </template>
              </Disclosure>
              <JobCommission
                v-if="
                  !detail.company_internal &&
                  (permissions.includes('jobs.manage') ||
                    permissions.includes('finance.gross.read') ||
                    permissions.includes('courses.manage')) &&
                  capabilities
                "
                :key="detail.id"
                :job="detail"
                :internal="capabilities.edition === 'internal'"
                @saved="reload"
              />
              <JobLinks :key="detail.id" :job="detail.id" :lms="capabilities?.lms === true" />
              <JobRequirements
                v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
                :key="detail.id"
                :job="detail.id"
              />
              <JobBriefing :key="detail.id" :job="detail" />
              <JobPublication
                v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
                :key="detail.id"
                :job="detail.id"
                @changed="reload"
              />
              <template v-if="review?.state === 'accepted' && review.allocation">
                <Button variant="outline" class="justify-self-start rounded-full" as-child
                  ><RouterLink :to="{ path: '/changes', query: { claim: review.allocation.id } }"
                    >Änderungen anfragen</RouterLink
                  ></Button
                >
                <JobSickDay :assignment="review.allocation" :zone="detail.time_zone" @released="released" />
              </template>
            </template>
          </Card>
        </div>
      </template>
      <AsyncState
        v-else
        :state="detailError ?? 'loading'"
        :message="selected ? undefined : 'Der Auftragslink ist ungültig.'"
        @retry="refresh++"
      />
    </article>
    <Dialog
      v-if="capabilities?.edition === 'internal'"
      v-model:open="personalHubOpen"
      title="Empfehlungen, Favoriten & Warteliste"
      description="Passende offene Aufträge, deine gespeicherten Favoriten und aktive Wartelisteneinträge."
      class="w-[min(48rem,calc(100%-2rem))]"
    >
      <JobsPersonalHub v-if="personalHubOpen" @select="openFromHub" />
    </Dialog>
  </div>
</template>
