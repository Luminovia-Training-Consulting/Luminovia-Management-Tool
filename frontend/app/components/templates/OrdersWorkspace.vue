<script setup lang="ts">
import { ArrowLeftRight, ChevronRight, ClipboardCheck } from 'lucide-vue-next'
import { defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
const InternalCoursePricesCard = defineAsyncComponent(
  () => import('~/components/templates/InternalCoursePricesCard.vue'),
)
const JobSubstitutionsCard = defineAsyncComponent(
  () => import('~/components/organisms/JobSubstitutionsCard.vue'),
)
import AsyncState from '~/components/molecules/AsyncState.vue'
import OrderHistorySection from '~/components/molecules/OrderHistorySection.vue'
import OrderListHeader from '~/components/molecules/OrderListHeader.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import OrderActivity from '~/components/organisms/OrderActivity.vue'
import OrderDetails from '~/components/organisms/OrderDetails.vue'
import AssignmentCompensation from '~/components/templates/AssignmentCompensation.vue'
import JobLinks from '~/components/templates/JobLinks.vue'
import JobSickDay from '~/components/templates/JobSickDay.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { useInstallation } from '~/composables/useInstallation'
import { useOrdersWorkspace } from '~/composables/useOrdersWorkspace'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { jobError, type JobError } from '~/lib/jobs'
import { loadJobSubstitutions, type JobSubstitution } from '~/lib/job-substitutions'

const { capabilities } = useInstallation()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const localZone = Intl.DateTimeFormat().resolvedOptions().timeZone
const sickDayNotice = ref('')
const pricesNotice = ref('')
const substitutionsOpen = ref(false)
const substitutions = shallowRef<JobSubstitution[]>([])
const substitutionsState = ref<JobError | 'loading'>()
const substitutionsLoaded = ref(false)
let substitutionsController: AbortController | undefined

onScopeDispose(() => substitutionsController?.abort())

async function loadSubstitutions() {
  const actor = session.value
  substitutionsController?.abort()
  if (!client || !actor) {
    substitutions.value = []
    substitutionsState.value = 'denied'
    substitutionsLoaded.value = false
    return
  }
  const controller = new AbortController()
  substitutionsController = controller
  substitutionsState.value = 'loading'
  try {
    const items = await loadJobSubstitutions(client, actor, controller.signal, null)
    if (controller.signal.aborted) return
    substitutions.value = items
    substitutionsLoaded.value = true
    substitutionsState.value = undefined
  } catch (error) {
    if (controller.signal.aborted) return
    substitutionsState.value = jobError(error)
  }
}

watch(
  () => session.value?.user.id,
  () => {
    substitutionsController?.abort()
    substitutions.value = []
    substitutionsLoaded.value = false
    substitutionsState.value = undefined
    if (substitutionsOpen.value) void loadSubstitutions()
  },
  { flush: 'sync' },
)

watch(substitutionsOpen, (open) => {
  if (open && !substitutionsLoaded.value && substitutionsState.value !== 'loading') {
    void loadSubstitutions()
  }
})

const {
  month,
  monthLabel,
  query,
  rows,
  filtered,
  selected,
  historyOpen,
  historyPage,
  historyRows,
  historyMore,
  historyStatus,
  historyRetry,
  allocation,
  activity,
  withdrawalError,
  receipt,
  files,
  refresh,
  retry,
  status,
  detailError,
  fileError,
  pending,
  failed,
  canManageJobs,
  currentUserId,
  choose,
  upcoming,
  move,
  withdraw,
  download,
} = useOrdersWorkspace()

watch(selected, () => {
  sickDayNotice.value = ''
})

function released() {
  sickDayNotice.value = 'Krankmeldung erfasst. Die freigegebenen Termine stehen als Vertretung bereit.'
  refresh.value++
  retry.value++
}
</script>

<template>
  <div class="flex items-start gap-5">
    <div class="grid min-w-0 flex-1 gap-4">
      <div class="flex flex-wrap items-center gap-2">
        <Button v-if="canManageJobs" variant="accent" shape="pill" as-child>
          <RouterLink to="/job-board">Alle besetzten Aufträge (Auftragsverwaltung)</RouterLink>
        </Button>
        <Button variant="outline" shape="pill" as-child>
          <RouterLink to="/changes"><ArrowLeftRight aria-hidden="true" />Auftragsänderungen</RouterLink>
        </Button>
        <Button variant="outline" shape="pill" as-child>
          <RouterLink to="/delivery?view=evidence"
            ><ClipboardCheck aria-hidden="true" />Leistungsnachweise</RouterLink
          >
        </Button>
      </div>
      <Alert v-if="pricesNotice" tone="success">{{ pricesNotice }}</Alert>
      <InternalCoursePricesCard
        v-if="currentUserId && permissions.includes('finance.manage')"
        @saved="(count) => (pricesNotice = `${count} Kundenpreise wurden gespeichert.`)"
      />
      <Disclosure v-model:open="substitutionsOpen" label="Vertretungen" class="rounded-2xl">
        <JobSubstitutionsCard
          v-if="substitutionsOpen"
          :items="substitutions"
          :state="substitutionsState"
          :loaded="substitutionsLoaded"
          :busy="substitutionsState === 'loading'"
          @refresh="loadSubstitutions"
          @retry="loadSubstitutions"
        />
      </Disclosure>
      <Card accent="peach" class="min-w-0 overflow-hidden rounded-2xl p-0">
        <OrderListHeader
          v-model:query="query"
          :receipt="receipt"
          :month="month"
          :month-label="monthLabel"
          :show-limit-notice="!month && rows.length === 100"
          @refresh="refresh++"
          @upcoming="upcoming"
          @move="move"
        />
        <AsyncState v-if="status" :state="status" @retry="refresh++" />
        <AsyncState
          v-else-if="!filtered.length"
          state="empty"
          message="Keine bestätigten Aufträge für diese Auswahl."
        />
        <ul v-else class="divide-y divide-hairline/80">
          <li v-for="order in filtered" :key="order.id">
            <Button
              variant="ghost"
              :class="[
                'w-full justify-between rounded-none px-5 py-4 text-left whitespace-normal',
                selected?.id === order.id &&
                  'bg-primary/10 text-primary hover:bg-primary/15 hover:text-primary',
              ]"
              :aria-pressed="selected?.id === order.id"
              @click="choose(order.id)"
            >
              <span class="min-w-0 wrap-anywhere">{{ order.title }}</span><ChevronRight
                aria-hidden="true"
                class="shrink-0"
              />
            </Button>
          </li>
        </ul>
        <OrderHistorySection
          v-if="!status"
          :open="historyOpen"
          :can-manage-jobs="canManageJobs"
          :status="historyStatus"
          :rows="historyRows"
          :page="historyPage"
          :more="historyMore"
          @toggle="historyOpen = !historyOpen"
          @retry="historyRetry++"
          @page-change="historyPage += $event"
        />
      </Card>
    </div>
    <DetailInspector
      :open="!!selected"
      :title="selected?.title ?? 'Auftrag'"
      @update:open="
        (open) => {
          if (!open) choose()
        }
      "
    >
      <AsyncState v-if="detailError" :state="detailError" @retry="retry++" />
      <template v-else-if="allocation">
        <OrderDetails
          :allocation="allocation"
          :files="files"
          :file-error="fileError"
          :pending="pending"
          :failed="failed"
          @retry="retry++"
          @download="download"
        />
        <Alert v-if="sickDayNotice" tone="success">{{ sickDayNotice }}</Alert>
        <JobLinks :job="allocation.job_id" :lms="capabilities?.lms === true" />
        <template v-if="allocation.lecturer_id === currentUserId">
          <Button variant="accent" shape="pill" size="sm" class="justify-self-start" as-child>
            <RouterLink :to="{ path: '/changes', query: { claim: allocation.id } }">
              <ArrowLeftRight aria-hidden="true" />Änderungen anfragen
            </RouterLink>
          </Button>
          <JobSickDay :assignment="allocation" :zone="localZone" @released="released" />
        </template>
        <AssignmentCompensation
          v-if="allocation.lecturer_id === currentUserId"
          :key="allocation.id"
          :claim="allocation.id"
        />
        <OrderActivity
          v-if="activity"
          :context="activity.context"
          :withdrawal="activity.withdrawal"
          :busy="!!pending"
          :failure="withdrawalError"
          @withdraw="withdraw"
          @retry="retry++"
        />
        <AsyncState v-else state="loading" />
      </template>
      <AsyncState v-else state="loading" />
    </DetailInspector>
  </div>
</template>
