<script setup lang="ts">
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, onScopeDispose, ref, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobBoardTargetArchiveModal from '~/components/molecules/JobBoardTargetArchiveModal.vue'
import JobBoardTargetFilesDisclosure from '~/components/organisms/JobBoardTargetFilesDisclosure.vue'
import JobBoardTargetHeader from '~/components/organisms/JobBoardTargetHeader.vue'
import JobOverview from '~/components/organisms/JobOverview.vue'
import { jobBoardUploadScopeItems, useJobBoardTargetFiles } from '~/composables/jobs/useJobBoardTargetFiles'
import { useJobBoardTargetLifecycle } from '~/composables/jobs/useJobBoardTargetLifecycle'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import { abortSignalAny } from '~/lib/abort-signal'
import { deletionAccess } from '~/lib/entity-removal'
import { boardTarget, decideWithdrawal, type WithdrawalCase } from '~/lib/job-board'
import { jobId } from '~/lib/jobs'
import { invalidateDomainQueries } from '~/lib/query-client'

const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobPublication = defineAsyncComponent(() => import('~/components/templates/JobPublication.vue'))
const JobRequirements = defineAsyncComponent(() => import('~/components/templates/JobRequirements.vue'))
const JobBriefing = defineAsyncComponent(() => import('~/components/templates/JobBriefing.vue'))
const JobWithdrawals = defineAsyncComponent(() => import('~/components/organisms/JobWithdrawals.vue'))
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))
const JobLinks = defineAsyncComponent(() => import('~/components/templates/JobLinks.vue'))

const config = useRuntimeConfig().public
const route = useRoute(),
  router = useRouter()
const portal = usePortal()
const { session: authSession, permissions } = usePortalAuth()
const { capabilities } = useInstallation()

const canManageCommission = computed(
  () =>
    permissions.value.includes('jobs.manage') ||
    permissions.value.includes('finance.gross.read') ||
    permissions.value.includes('courses.manage'),
)
const revisionKey = ref(0)
const deletionOpen = ref(false)
const editOpen = ref(false)
const canDeleteJob = ref(false)
const open = ref(false)
const saved = ref('')

const deletionAbort = new AbortController()
let accessAbort: AbortController | undefined

const deletionCtx = computed(() =>
  portal && authSession.value
    ? { client: portal, session: authSession.value, signal: deletionAbort.signal }
    : undefined,
)
const id = computed(() => jobId(route.query.job))
const valid = computed(
  () => id.value && (route.query.withdrawal === undefined || jobId(route.query.withdrawal)),
)
const { state, data, busy, error, retry, run } = useScopedAction(
  () => (valid.value ? route.fullPath : undefined),
  (_, ctx) => boardTarget(ctx, route.query.job, route.query.withdrawal),
)
const selected = computed(() => data.value?.requests.items.find((r) => r.id === data.value?.requested))
const canArchive = computed(
  () =>
    Boolean(data.value) &&
    permissions.value.includes('jobs.manage') &&
    !data.value?.detail.dispatch_only &&
    data.value?.detail.confirmed_count === 0 &&
    data.value?.detail.status !== 'archived',
)
const canEdit = computed(
  () =>
    Boolean(data.value) &&
    permissions.value.includes('jobs.manage') &&
    !data.value?.detail.dispatch_only &&
    data.value?.detail.status !== 'archived',
)
const canDuplicate = computed(
  () => Boolean(data.value) && permissions.value.includes('jobs.manage') && !data.value?.detail.dispatch_only,
)

const {
  emptySelection,
  filesOpen,
  jobFiles,
  filesLoading,
  filesError,
  filesNotice,
  uploadScope,
  uploadFile,
  uploadBusy,
  resetFiles,
  onUploadScopeChange,
  toggleJobFiles,
  downloadJobFile,
  selectUploadFile,
  submitJobFile,
} = useJobBoardTargetFiles({
  getPortal: () => portal,
  getSession: () => authSession.value,
  getPermissions: () => permissions.value,
  getConfig: () => config,
  getJobId: () => data.value?.detail.id,
})

const {
  archiveOpen,
  archiving,
  archiveError,
  duplicating,
  actionError,
  offerDelivery,
  offerDeliveryLoading,
  offerDeliveryError,
  resetLifecycle,
  clearOfferDelivery,
  loadOfferDelivery,
  duplicateCurrentJob,
  confirmArchive,
} = useJobBoardTargetLifecycle({
  getPortal: () => portal,
  getSession: () => authSession.value,
  getJobId: () => data.value?.detail.id,
  canDuplicate: () => canDuplicate.value,
  canArchive: () => canArchive.value,
  onClearSaved: () => {
    saved.value = ''
  },
  onDuplicated: (nextId) => {
    invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    void router.push({ path: '/job-board', query: { job: nextId } })
  },
  onArchived: () => {
    saved.value = 'Auftrag archiviert.'
    invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    refreshDetail()
  },
})

function resetTransient() {
  resetLifecycle()
  resetFiles()
}

onScopeDispose(() => {
  deletionAbort.abort()
  accessAbort?.abort()
  resetTransient()
})

watch(data, (value) => {
  open.value = !!value && !!value.requests.items.length && (!value.requested || !!selected.value)
})
watch([() => data.value?.detail.id, () => authSession.value?.user.id], resetTransient)
watch(
  [
    () => Boolean(data.value?.detail),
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

function close() {
  if (!busy.value) open.value = false
}
function refreshDetail() {
  clearOfferDelivery()
  revisionKey.value++
  retry.value++
}
function changed(job: string) {
  invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  if (job !== id.value) void router.push({ path: '/job-board', query: { job } })
  else refreshDetail()
}
function onEdited() {
  saved.value = 'Auftrag gespeichert.'
  actionError.value = ''
  invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  refreshDetail()
}
function onDeleted() {
  deletionOpen.value = false
  invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  void router.push('/job-board')
}
function decide(item: WithdrawalCase, approve: boolean, reason: string) {
  if (!data.value?.requests.items.includes(item)) return
  void run(
    (_, current, key) =>
      decideWithdrawal(current.ctx, item, approve, reason, key([item.id, approve, reason.trim()])),
    () => {
      saved.value = approve ? 'Rückgabe genehmigt.' : 'Rückgabe abgelehnt.'
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
      refreshDetail()
    },
  )
}
</script>
<template>
  <section class="mx-auto max-w-4xl min-w-0 space-y-4">
    <template v-if="!valid || !data">
      <header class="flex flex-wrap gap-2">
        <UButton to="/job-board" color="neutral" variant="outline" class="rounded-full"
          >Zur Auftragsverwaltung</UButton
        >
      </header>
      <AsyncState v-if="!valid" state="denied" message="Ungültiger Auftragslink." />
      <AsyncState v-else :state="state" @retry="retry++" />
    </template>
    <template v-else>
      <JobBoardTargetHeader
        :title="data.detail.title"
        :job-id="data.detail.id"
        :can-edit="canEdit"
        :can-duplicate="canDuplicate"
        :duplicating="duplicating"
        :can-archive="canArchive"
        :can-delete="canDeleteJob && Boolean(deletionCtx)"
        @edit="editOpen = true"
        @duplicate="duplicateCurrentJob"
        @archive="archiveOpen = true"
        @delete="deletionOpen = true"
      />
      <UAlert v-if="saved" color="success" variant="subtle" role="status" :title="saved" />
      <UAlert
        v-else-if="data.requested && !selected"
        color="warning"
        variant="subtle"
        role="status"
        title="Dieser Antrag steht nicht zur Prüfung bereit."
      />
      <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :title="actionError" />
      <UButton v-if="data.requests.items.length" class="rounded-full" @click="open = true"
        >Rückgaben prüfen · {{ data.requests.items.length }}</UButton
      >
      <p v-else class="text-sm text-muted">Keine offenen Rückgaben zur Prüfung.</p>
      <JobOverview
        :job="data.detail"
        verified
        :delivery="offerDelivery"
        :delivery-loading="offerDeliveryLoading"
        :delivery-error="offerDeliveryError"
        @load-delivery="loadOfferDelivery(data.detail.id)"
      />
      <JobStaffing :key="`staffing-${data.detail.id}-${revisionKey}`" :job="data.detail" @changed="changed" />
      <JobBoardTargetFilesDisclosure
        v-if="!data.detail.dispatch_only"
        :open="filesOpen"
        :job-id="data.detail.id"
        :files-notice="filesNotice"
        :files-error="filesError"
        :files-loading="filesLoading"
        :job-files="jobFiles"
        :empty-selection="emptySelection"
        :can-manage="permissions.includes('jobs.manage')"
        :upload-scope="uploadScope"
        :upload-scope-items="jobBoardUploadScopeItems"
        :upload-busy="uploadBusy"
        :upload-file="uploadFile"
        @toggle="toggleJobFiles"
        @download="downloadJobFile"
        @upload-scope-change="onUploadScopeChange"
        @select-file="selectUploadFile"
        @submit-file="submitJobFile"
      />
      <JobDirectEditDialog
        v-if="editOpen"
        :open="editOpen"
        :job-id="data.detail.id"
        :job-title="data.detail.title"
        :company-internal="data.detail.company_internal"
        @update:open="editOpen = $event"
        @saved="onEdited"
      />
      <JobBoardTargetArchiveModal
        :open="archiveOpen"
        :title="data.detail.title"
        :archiving="archiving"
        :archive-error="archiveError"
        @close="archiveOpen = false"
        @confirm="confirmArchive"
      />
      <PermanentDeletionDialog
        v-if="deletionOpen && deletionCtx"
        :open="deletionOpen"
        :ctx="deletionCtx"
        kind="job"
        :target-id="data.detail.id"
        :target-label="data.detail.title || 'Auftrag'"
        @update:open="deletionOpen = $event"
        @deleted="onDeleted"
      />
      <JobCommission
        v-if="
          !data.detail.dispatch_only && !data.detail.company_internal && canManageCommission && capabilities
        "
        :key="`commission-${data.detail.id}-${revisionKey}`"
        :job="data.detail"
        :internal="capabilities.edition === 'internal'"
        @saved="retry++"
      />
      <JobLinks
        v-if="!data.detail.dispatch_only"
        :key="`links-${data.detail.id}-${revisionKey}`"
        :job="data.detail.id"
        :lms="capabilities?.lms === true"
      />
      <JobPublication
        v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
        :key="`publication-${data.detail.id}-${revisionKey}`"
        :job="data.detail.id"
        @changed="refreshDetail"
      />
      <JobRequirements
        v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
        :key="`requirements-${data.detail.id}-${revisionKey}`"
        :job="data.detail.id"
      />
      <JobBriefing
        v-if="!data.detail.dispatch_only"
        :key="`briefing-${data.detail.id}-${revisionKey}`"
        :job="data.detail"
      />
      <JobWithdrawals
        v-if="open"
        :preferred="selected?.id"
        :limited="data.requests.limited"
        :items="data.requests.items"
        :busy="busy"
        :failed="!!error"
        @close="close"
        @reload="refreshDetail"
        @decide="decide"
      />
    </template>
  </section>
</template>
