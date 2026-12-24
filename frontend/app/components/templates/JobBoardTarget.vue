<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { Archive, Pencil, Trash2 } from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobOverview from '~/components/organisms/JobOverview.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import { deletionAccess } from '~/lib/entity-removal'
import { boardTarget, decideWithdrawal, type WithdrawalCase } from '~/lib/job-board'
import { jobId } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainCache } from '~/lib/query-cache'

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

const lifecycleVersionSchema = z.object({ version: z.int().nonnegative() })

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
const deletionOpen = ref(false)
const editOpen = ref(false)
const archiveOpen = ref(false)
const archiving = ref(false)
const archiveError = ref('')
const canDeleteJob = ref(false)
const deletionAbort = new AbortController()
let archiveAbort: AbortController | undefined
let accessAbort: AbortController | undefined
onScopeDispose(() => {
  deletionAbort.abort()
  archiveAbort?.abort()
  accessAbort?.abort()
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
watch(data, (value) => {
  open.value = !!value && !!value.requests.items.length && (!value.requested || !!selected.value)
})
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
function close() {
  if (!busy.value) open.value = false
}
function changed(job: string) {
  invalidateDomainCache('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  if (job !== id.value) void router.push({ path: '/job-board', query: { job } })
  else retry.value++
}
function onEdited() {
  saved.value = 'Auftrag gespeichert.'
  invalidateDomainCache('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  retry.value++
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
    invalidateDomainCache('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
    retry.value++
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
  invalidateDomainCache('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  void router.push('/job-board')
}
function decide(item: WithdrawalCase, approve: boolean, reason: string) {
  if (!data.value?.requests.items.includes(item)) return
  void run(
    (_, current, key) =>
      decideWithdrawal(current.ctx, item, approve, reason, key([item.id, approve, reason.trim()])),
    () => {
      saved.value = approve ? 'Rückgabe genehmigt.' : 'Rückgabe abgelehnt.'
      invalidateDomainCache('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
      retry.value++
    },
  )
}
</script>
<template>
  <section class="mx-auto max-w-4xl space-y-4">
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
      <Button v-if="data.requests.items.length" shape="pill" @click="open = true"
        >Rückgaben prüfen · {{ data.requests.items.length }}</Button
      >
      <p v-else class="text-sm text-muted-foreground">Keine offenen Rückgaben zur Prüfung.</p>
      <JobOverview :job="data.detail" verified />
      <JobStaffing :job="data.detail" @changed="changed" />
      <JobDirectEditDialog
        v-if="editOpen"
        :open="editOpen"
        :job-id="data.detail.id"
        :job-title="data.detail.title"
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
        :key="'commission-' + data.detail.id"
        :job="data.detail"
        :internal="capabilities.edition === 'internal'"
        @saved="retry++"
      />
      <JobLinks
        v-if="!data.detail.dispatch_only"
        :key="'links-' + data.detail.id"
        :job="data.detail.id"
        :lms="capabilities?.lms === true"
      />
      <JobPublication :job="data.detail.id" @changed="retry++" />
      <JobRequirements :job="data.detail.id" />
      <JobBriefing v-if="!data.detail.dispatch_only" :job="data.detail" />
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
