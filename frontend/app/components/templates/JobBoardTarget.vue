<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { RouterLink } from 'vue-router'
import { computed, defineAsyncComponent, onScopeDispose, ref, watch } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import { boardTarget, decideWithdrawal, type WithdrawalCase } from '~/lib/job-board'
import { jobId } from '~/lib/jobs'
import { invalidateDomainCache } from '~/lib/query-cache'
const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobPublication = defineAsyncComponent(() => import('~/components/templates/JobPublication.vue'))
const JobRequirements = defineAsyncComponent(() => import('~/components/templates/JobRequirements.vue'))
const JobBriefing = defineAsyncComponent(() => import('~/components/templates/JobBriefing.vue'))
const JobWithdrawals = defineAsyncComponent(() => import('~/components/organisms/JobWithdrawals.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
import JobOverview from '~/components/organisms/JobOverview.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))
const JobLinks = defineAsyncComponent(() => import('~/components/templates/JobLinks.vue'))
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
const deletionAbort = new AbortController()
onScopeDispose(() => deletionAbort.abort())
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
watch(data, (value) => {
  open.value = !!value && !!value.requests.items.length && (!value.requested || !!selected.value)
})
function close() {
  if (!busy.value) open.value = false
}
function changed(job: string) {
  invalidateDomainCache('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
  if (job !== id.value) void router.push({ path: '/job-board', query: { job } })
  else retry.value++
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
      <template
        v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal' && deletionCtx"
      >
        <Button variant="outline" class="justify-self-start text-danger" @click="deletionOpen = true">
          Auftrag endgültig löschen
        </Button>
        <PermanentDeletionDialog
          v-if="deletionOpen"
          :open="deletionOpen"
          :ctx="deletionCtx"
          kind="job"
          :target-id="data.detail.id"
          :target-label="data.detail.title || 'Auftrag'"
          @update:open="deletionOpen = $event"
          @deleted="onDeleted"
        />
      </template>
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
