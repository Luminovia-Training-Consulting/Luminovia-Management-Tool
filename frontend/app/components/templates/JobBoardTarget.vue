<script setup lang="ts">
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { Archive, Copy, FolderOpen, Pencil, Trash2 } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileList from '~/components/organisms/FileList.vue'
import JobOverview, { type OfferDeliverySummary } from '~/components/organisms/JobOverview.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import { downloadDocument } from '~/lib/document-download'
import { acceptedFiles, uploadDocument, uploadFailure } from '~/lib/document-upload'
import { deletionAccess } from '~/lib/entity-removal'
import { scopes, type LibraryFile } from '~/lib/files'
import { boardTarget, decideWithdrawal, type WithdrawalCase } from '~/lib/job-board'
import { jobId } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries } from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'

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

const lifecycleVersionSchema = z.object({
  version: z.int().nonnegative(),
  can_duplicate: z.boolean().optional(),
})
const offerDeliverySchema = z
  .object({
    mode: z.string().nullable().optional(),
    locations: z
      .array(z.object({ city: z.string().nullable().optional(), country: z.string().nullable().optional() }))
      .optional(),
  })
  .nullable()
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
const archiveOpen = ref(false)
const archiving = ref(false)
const archiveError = ref('')
const duplicating = ref(false)
const actionError = ref('')
const canDeleteJob = ref(false)
const offerDelivery = shallowRef<OfferDeliverySummary | null | undefined>(undefined)
const offerDeliveryLoading = ref(false)
const offerDeliveryError = ref(false)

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

const deletionAbort = new AbortController()
let archiveAbort: AbortController | undefined
let duplicateAbort: AbortController | undefined
let deliveryAbort: AbortController | undefined
let filesAbort: AbortController | undefined
let uploadAbort: AbortController | undefined
let downloadAbort: AbortController | undefined
let accessAbort: AbortController | undefined

function resetTransient() {
  deliveryAbort?.abort()
  filesAbort?.abort()
  uploadAbort?.abort()
  downloadAbort?.abort()
  archiveAbort?.abort()
  duplicateAbort?.abort()
  deliveryAbort = undefined
  filesAbort = undefined
  uploadAbort = undefined
  downloadAbort = undefined
  archiveAbort = undefined
  duplicateAbort = undefined
  offerDelivery.value = undefined
  offerDeliveryLoading.value = false
  offerDeliveryError.value = false
  filesOpen.value = false
  jobFiles.value = []
  filesLoading.value = false
  filesError.value = ''
  filesNotice.value = ''
  uploadFile.value = undefined
  uploadBusy.value = false
  uploadKey = ''
  duplicating.value = false
  actionError.value = ''
  archiveOpen.value = false
  archiving.value = false
  archiveError.value = ''
}

onScopeDispose(() => {
  deletionAbort.abort()
  accessAbort?.abort()
  resetTransient()
})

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
const open = ref(false),
  saved = ref('')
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
async function loadOfferDelivery(jobKey: string) {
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
      { p_job_id: jobKey },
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
async function loadJobFiles(jobKey: string) {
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
        p_job: jobKey,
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
    if (filesAbort === controller) {
      filesAbort = undefined
      filesLoading.value = false
    }
  }
}
function toggleJobFiles(isOpen: boolean) {
  filesOpen.value = isOpen
  if (isOpen && data.value) void loadJobFiles(data.value.detail.id)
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
async function submitJobFile(jobKey: string) {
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
      { scope: uploadScope.value, kind: 'material', jobId: jobKey },
      file,
      uploadKey || crypto.randomUUID(),
      controller.signal,
    )
    if (controller.signal.aborted) return
    uploadFile.value = undefined
    uploadKey = ''
    filesNotice.value = 'Datei hochgeladen.'
    void loadJobFiles(jobKey)
  } catch (cause) {
    if (!controller.signal.aborted) filesError.value = uploadFailure(cause)
  } finally {
    if (uploadAbort === controller) {
      uploadAbort = undefined
      uploadBusy.value = false
    }
  }
}
function close() {
  if (!busy.value) open.value = false
}
function refreshDetail() {
  offerDelivery.value = undefined
  offerDeliveryError.value = false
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
async function duplicateCurrentJob() {
  const detail = data.value?.detail
  if (!portal || !authSession.value || !detail || !canDuplicate.value || duplicating.value) return
  duplicateAbort?.abort()
  const controller = new AbortController()
  duplicateAbort = controller
  duplicating.value = true
  saved.value = ''
  actionError.value = ''
  try {
    const rawLifecycle = await sessionRequest(
      portal,
      authSession.value,
      'job_lifecycle',
      { p_job_id: detail.id },
      controller.signal,
    )
    const lifecycle = lifecycleVersionSchema.parse(rawLifecycle)
    if (lifecycle.can_duplicate === false) {
      actionError.value = 'Dieser Auftrag kann derzeit nicht dupliziert werden.'
      return
    }
    const receipt = await sessionRequest(
      portal,
      authSession.value,
      'manage_job_offer',
      {
        p_job_id: detail.id,
        p_expected_version: lifecycle.version,
        p_action: 'duplicate',
        p_payload: {},
        p_request_id: crypto.randomUUID(),
      },
      controller.signal,
    )
    const nextId = z.uuid().parse(receipt)
    if (nextId === detail.id) throw new Error('duplicate_conflict')
    if (controller.signal.aborted) return
    invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    void router.push({ path: '/job-board', query: { job: nextId } })
  } catch {
    if (!controller.signal.aborted) actionError.value = 'Auftrag konnte nicht dupliziert werden.'
  } finally {
    if (duplicateAbort === controller) {
      duplicateAbort = undefined
      duplicating.value = false
    }
  }
}
async function confirmArchive() {
  const detail = data.value?.detail
  if (!portal || !authSession.value || !detail || !canArchive.value || archiving.value) return
  archiveAbort?.abort()
  const controller = new AbortController()
  archiveAbort = controller
  archiving.value = true
  archiveError.value = ''
  try {
    const rawLifecycle = await sessionRequest(
      portal,
      authSession.value,
      'job_lifecycle',
      { p_job_id: detail.id },
      controller.signal,
    )
    const lifecycle = lifecycleVersionSchema.parse(rawLifecycle)
    const receipt = await sessionRequest(
      portal,
      authSession.value,
      'manage_job_offer',
      {
        p_job_id: detail.id,
        p_expected_version: lifecycle.version,
        p_action: 'archived',
        p_payload: {},
        p_request_id: crypto.randomUUID(),
      },
      controller.signal,
    )
    if (receipt !== detail.id) throw new Error('archive_conflict')
    if (controller.signal.aborted) return
    archiveOpen.value = false
    saved.value = 'Auftrag archiviert.'
    invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    refreshDetail()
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
        <Button variant="outline" shape="pill" as-child
          ><RouterLink to="/job-board">Zur Auftragsverwaltung</RouterLink></Button
        >
      </header>
      <AsyncState v-if="!valid" state="denied" message="Ungültiger Auftragslink." />
      <AsyncState v-else :state="state" @retry="retry++" />
    </template>
    <template v-else>
      <PageHeader :level="2" accent="peach" eyebrow="Auftragsverwaltung" :title="data.detail.title">
        <template #actions>
          <Button variant="outline" shape="pill" as-child
            ><RouterLink to="/job-board">Zur Auftragsverwaltung</RouterLink></Button
          >
          <Button variant="outline" shape="pill" as-child
            ><RouterLink :to="{ path: '/jobs', query: { job: data.detail.id } }"
              >Angebot öffnen</RouterLink
            ></Button
          >
          <Button v-if="canEdit" variant="outline" shape="pill" @click="editOpen = true">
            <Pencil class="size-3.5" aria-hidden="true" />
            Bearbeiten
          </Button>
          <Button
            v-if="canDuplicate"
            variant="outline"
            shape="pill"
            :disabled="duplicating"
            @click="duplicateCurrentJob"
          >
            <Copy class="size-3.5" aria-hidden="true" />
            {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
          </Button>
          <Button v-if="canArchive" variant="outline" shape="pill" @click="archiveOpen = true">
            <Archive class="size-3.5" aria-hidden="true" />
            Archivieren
          </Button>
          <Button
            v-if="canDeleteJob && deletionCtx"
            variant="outline"
            shape="pill"
            class="text-danger hover:border-danger/60 hover:bg-danger/10"
            @click="deletionOpen = true"
          >
            <Trash2 class="size-3.5" aria-hidden="true" />
            Auftrag löschen
          </Button>
        </template>
      </PageHeader>
      <Alert v-if="saved" tone="success">{{ saved }}</Alert>
      <Alert v-else-if="data.requested && !selected" tone="warning">
        Dieser Antrag steht nicht zur Prüfung bereit.
      </Alert>
      <Alert v-if="actionError" tone="destructive">{{ actionError }}</Alert>
      <Button v-if="data.requests.items.length" shape="pill" @click="open = true"
        >Rückgaben prüfen · {{ data.requests.items.length }}</Button
      >
      <p v-else class="text-sm text-muted-foreground">Keine offenen Rückgaben zur Prüfung.</p>
      <JobOverview
        :job="data.detail"
        verified
        :delivery="offerDelivery"
        :delivery-loading="offerDeliveryLoading"
        :delivery-error="offerDeliveryError"
        @load-delivery="loadOfferDelivery(data.detail.id)"
      />
      <JobStaffing :key="`staffing-${data.detail.id}-${revisionKey}`" :job="data.detail" @changed="changed" />
      <Disclosure
        v-if="!data.detail.dispatch_only"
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
              <Button size="sm" shape="pill" :disabled="uploadBusy" @click="submitJobFile(data.detail.id)">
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
      <JobDirectEditDialog
        v-if="editOpen"
        :open="editOpen"
        :job-id="data.detail.id"
        :job-title="data.detail.title"
        :company-internal="data.detail.company_internal"
        @update:open="editOpen = $event"
        @saved="onEdited"
      />
      <Dialog
        :open="archiveOpen"
        title="Auftrag archivieren"
        :description="data.detail.title"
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
            <Button :disabled="archiving" @click="confirmArchive">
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
        @decide="decide"
      />
    </template>
  </section>
</template>
