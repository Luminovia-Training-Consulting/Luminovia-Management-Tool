<script setup lang="ts">
import AssignmentCompensation from '~/components/templates/AssignmentCompensation.vue'
import { computed, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { ChevronLeft, ChevronRight, RefreshCw } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import OrderActivity from '~/components/organisms/OrderActivity.vue'
import { inspectOrder, requestWithdrawal, withdrawalLabels } from '~/lib/order-inspector'
import OrderDetails from '~/components/organisms/OrderDetails.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { jobId, jobError, type JobError } from '~/lib/jobs'
import { downloadDocument } from '~/lib/document-download'
import {
  readOrders,
  assignmentHistory,
  eventLabels,
  type AssignmentEvent,
  readAllocation,
  readOrderFiles,
  orderDownload,
  type Allocation,
  type Order,
  type OrderFile,
} from '~/lib/orders'

const client = usePortal()
const route = useRoute()
const router = useRouter()
const { authenticated, session, permissions } = usePortalAuth()
const config = useRuntimeConfig().public
const month = ref<Date | null>(null)
const query = ref('')
const rows = shallowRef<Order[]>([])
const linked = computed(() => jobId(route.query.job))
const selected = computed(() =>
  !status.value && linked.value
    ? (rows.value.find((row) => row.id === linked.value) ?? {
        id: linked.value,
        title: 'Bestätigter Auftrag',
      })
    : undefined,
)
function choose(id?: string) {
  void router.replace({ query: { ...route.query, job: id } })
}
const historyOpen = ref(false)
const historyPage = ref(0)
const historyRows = shallowRef<AssignmentEvent[]>([])
const historyMore = ref(false)
const historyStatus = ref<JobError | 'loading'>()
const historyRetry = ref(0)
const allocation = shallowRef<Allocation>()
const activity = shallowRef<Awaited<ReturnType<typeof inspectOrder>>>()
const withdrawalError = ref(false)
const receipt = ref('')
let prior: { reason: string; key: string } | undefined
watch(
  [session, authenticated],
  () => {
    receipt.value = ''
  },
  { flush: 'sync' },
)
const files = shallowRef<OrderFile[]>()
const refresh = ref(0)
const retry = ref(0)
const status = ref<JobError | 'loading'>()
const detailError = ref<JobError>()
const fileError = ref(false)
const pending = ref('')
const failed = ref('')
let detailSignal: AbortSignal | undefined
const formatter = new Intl.DateTimeFormat('de-DE', { month: 'long', year: 'numeric' })
const filtered = computed(() =>
  rows.value.filter((row) =>
    row.title.toLocaleLowerCase('de').includes(query.value.trim().toLocaleLowerCase('de')),
  ),
)
function upcoming() {
  choose()
  month.value = null
}
function move(delta: number) {
  choose()
  const reference = month.value ?? new Date()
  month.value = new Date(reference.getFullYear(), reference.getMonth() + delta, 1)
}
watch(
  [month, authenticated, session, () => permissions.value.includes('jobs.manage'), refresh],
  async (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    historyOpen.value = false
    historyPage.value = 0
    status.value = 'loading'
    rows.value = []
    if (!client || !session.value || !authenticated.value) {
      status.value = 'denied'
      return
    }
    try {
      const result = await readOrders(
        client,
        session.value,
        permissions.value,
        month.value,
        controller.signal,
      )
      if (controller.signal.aborted) return
      rows.value = result
      status.value = undefined
    } catch (error) {
      if (!controller.signal.aborted) status.value = jobError(error)
    }
  },
  { immediate: true, flush: 'sync' },
)

watch(
  [historyOpen, historyPage, historyRetry, session, status],
  async (_, __, cleanup) => {
    historyRows.value = []
    historyMore.value = false
    if (!historyOpen.value || status.value || !client || !session.value || !authenticated.value) return
    const controller = new AbortController()
    cleanup(() => controller.abort())
    historyStatus.value = 'loading'
    try {
      const result = await assignmentHistory(client, session.value, historyPage.value, controller.signal)
      if (controller.signal.aborted) return
      historyRows.value = result.events
      historyMore.value = result.more
      historyStatus.value = undefined
    } catch (error) {
      if (!controller.signal.aborted) historyStatus.value = jobError(error)
    }
  },
  { flush: 'sync' },
)

watch(
  [selected, retry],
  async ([order], _, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    const { signal } = controller
    detailSignal = signal
    activity.value = prior = undefined
    withdrawalError.value = false
    allocation.value = undefined
    files.value = undefined
    detailError.value = undefined
    fileError.value = false
    pending.value = ''
    failed.value = ''
    if (!client || !session.value || !order) return
    try {
      const current = await readAllocation(client, session.value, order.id, signal)
      if (signal.aborted) return
      allocation.value = current
      void inspectOrder({ client, session: session.value, signal }, current)
        .then((result) => {
          if (!signal.aborted) activity.value = result
        })
        .catch(() => {
          if (!signal.aborted) activity.value = { context: undefined, withdrawal: undefined }
        })
      const list = await readOrderFiles(client, session.value, current, signal)
      if (!signal.aborted) files.value = list
    } catch (error) {
      if (signal.aborted) return
      if (allocation.value) fileError.value = true
      else detailError.value = jobError(error)
    }
  },
  { flush: 'sync' },
)

async function withdraw(reason: string) {
  const signal = detailSignal
  const current = allocation.value
  const capability = activity.value?.withdrawal?.capability
  if (
    !client ||
    !authenticated.value ||
    !session.value ||
    !signal ||
    signal.aborted ||
    pending.value ||
    !current ||
    !capability
  )
    return
  pending.value = 'withdraw'
  withdrawalError.value = false
  if (prior?.reason !== reason) prior = { reason, key: crypto.randomUUID() }
  try {
    const result = await requestWithdrawal(
      { client, session: session.value, signal },
      current,
      capability,
      reason,
      prior.key,
    )
    if (signal.aborted) return
    receipt.value = 'Rückgabe · ' + withdrawalLabels[result.status]
    await router.replace({ query: { ...route.query, job: undefined } })
    refresh.value++
  } catch {
    if (!signal.aborted) withdrawalError.value = true
  } finally {
    if (!signal.aborted) pending.value = ''
  }
}

async function download(file: OrderFile) {
  const signal = detailSignal
  if (
    !client ||
    !session.value ||
    !allocation.value ||
    !signal ||
    signal.aborted ||
    pending.value ||
    !files.value?.includes(file)
  )
    return
  pending.value = file.id
  failed.value = ''
  try {
    const current = await readAllocation(client, session.value, allocation.value.job_id, signal)
    if (signal.aborted) return
    if (current.id !== allocation.value?.id) throw new Error('order_changed')
    await downloadDocument({
      client,
      session: session.value,
      config,
      signal,
      ...orderDownload(current, file, session.value.user.id),
    })
  } catch {
    if (!signal.aborted) failed.value = file.id
  } finally {
    if (!signal.aborted) pending.value = ''
  }
}
</script>

<template>
  <div class="flex items-start gap-5">
    <Card class="min-w-0 flex-1 overflow-hidden p-0">
      <header class="space-y-4 border-b p-5">
        <p v-if="receipt" role="status" class="text-sm">{{ receipt }}</p>
        <div class="flex items-center justify-between gap-3">
          <h2 class="text-lg font-semibold">Meine Aufträge</h2>
          <Button variant="ghost" size="icon" aria-label="Aufträge aktualisieren" @click="refresh++"
            ><RefreshCw aria-hidden="true"
          /></Button>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <Button :variant="month ? 'outline' : 'default'" :aria-pressed="!month" @click="upcoming"
            >Bevorstehend</Button
          >
          <Button v-if="!month" variant="outline" @click="move(0)">Monatsansicht</Button>
          <template v-else>
            <Button variant="outline" size="icon" aria-label="Vorheriger Monat" @click="move(-1)"
              ><ChevronLeft aria-hidden="true"
            /></Button>
            <span class="text-sm font-medium" aria-live="polite">{{ formatter.format(month) }}</span>
            <Button variant="outline" size="icon" aria-label="Nächster Monat" @click="move(1)"
              ><ChevronRight aria-hidden="true"
            /></Button>
          </template>
        </div>
        <SearchField v-model="query" label="Geladene Aufträge durchsuchen" placeholder="Auftrag suchen" />
        <p v-if="!month && rows.length === 100" class="text-xs text-muted-foreground">
          Die Liste ist auf 100 Aufträge begrenzt. Weitere Termine findest du in der Monatsansicht.
        </p>
      </header>
      <AsyncState v-if="status" :state="status" @retry="refresh++" />
      <AsyncState
        v-else-if="!filtered.length"
        state="empty"
        message="Keine bestätigten Aufträge für diese Auswahl."
      />
      <ul v-else class="divide-y">
        <li v-for="order in filtered" :key="order.id">
          <Button
            variant="ghost"
            class="w-full justify-between rounded-none px-5 py-4 text-left whitespace-normal"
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
      <section v-if="!status" class="space-y-3 border-t p-4">
        <Button variant="outline" :aria-expanded="historyOpen" @click="historyOpen = !historyOpen"
          >Auftragsverlauf</Button
        >
        <template v-if="historyOpen">
          <p v-if="permissions.includes('jobs.manage')" class="text-xs text-muted-foreground">
            Der Verlauf umfasst auch Änderungen an Aufträgen, die du verwaltest.
          </p>
          <AsyncState v-if="historyStatus" :state="historyStatus" @retry="historyRetry++" />
          <p v-else-if="!historyRows.length" class="text-sm text-muted-foreground">
            Keine Änderungen vorhanden.
          </p>
          <ol v-else class="divide-y text-sm">
            <li v-for="entry in historyRows" :key="entry.id" class="space-y-1 py-3">
              <strong>{{ entry.job_claims.jobs.title }}</strong>
              <p>
                {{ eventLabels[entry.event_type] }} · {{ new Date(entry.created_at).toLocaleString('de-DE') }}
              </p>
            </li>
          </ol>
          <div class="flex flex-wrap gap-2">
            <Button v-if="historyPage" variant="outline" @click="historyPage--">Neuere Ereignisse</Button>
            <Button v-if="historyMore" variant="outline" @click="historyPage++">Ältere Ereignisse</Button>
          </div>
        </template>
      </section>
    </Card>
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
        <AssignmentCompensation v-if="allocation.lecturer_id === session?.user.id" :key="allocation.id" :claim="allocation.id" />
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
