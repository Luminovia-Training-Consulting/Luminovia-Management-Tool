<script setup lang="ts">
import { useRoute } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobBoardColumn from '~/components/organisms/JobBoardColumn.vue'
import JobBoardHeader from '~/components/organisms/JobBoardHeader.vue'
import JobMoveInspector from '~/components/organisms/JobMoveInspector.vue'
import JobWithdrawals from '~/components/organisms/JobWithdrawals.vue'
import JobAppeals from '~/components/templates/JobAppeals.vue'
import JobBoardTarget from '~/components/templates/JobBoardTarget.vue'
import Alert from '~/components/ui/Alert.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  columns,
  decideWithdrawal,
  moveRequest,
  pendingWithdrawals,
  readBoard,
  transition,
  type BoardContext,
  type Move,
  type Offer,
  type WithdrawalCase,
} from '~/lib/job-board'
import { jobError, jobStatus, type JobError } from '~/lib/jobs'

const route = useRoute()
const targeted = computed(() => 'job' in route.query || 'withdrawal' in route.query)
const appeals = computed(() => route.query.view === 'appeals')
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const rows = shallowRef<Offer[]>([])
const query = ref('')
const grouped = computed(() => {
  const result: Record<Offer['status'], Offer[]> = { draft: [], published: [], filled: [], archived: [] }
  const needle = query.value.trim().toLocaleLowerCase('de')
  for (const row of rows.value)
    if (row.title.toLocaleLowerCase('de').includes(needle)) result[row.status].push(row)
  return result
})
const requests = shallowRef<Awaited<ReturnType<typeof pendingWithdrawals>>>()
const decisionFailed = ref(false)
let decision: { signature: string; key: string } | undefined
const draft = shallowRef<Move>()
const drag = shallowRef<Offer>()
const busy = ref(false)
const status = ref<JobError | 'loading'>()
const feedback = ref('')
const failed = ref('')
const reload = ref(0)
let scope: BoardContext | undefined
let previous: Move | undefined
watch(
  [session, authenticated, () => permissions.value.includes('jobs.manage'), reload, appeals, targeted],
  async (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    const { signal } = controller
    scope = undefined
    requests.value = decision = undefined
    decisionFailed.value = false
    rows.value = []
    draft.value = drag.value = previous = undefined
    failed.value = ''
    busy.value = false
    if (appeals.value || targeted.value) return
    if (!client || !authenticated.value || !session.value || !permissions.value.includes('jobs.manage')) {
      status.value = 'denied'
      return
    }
    scope = { client, session: session.value, permissions: permissions.value, signal }
    status.value = 'loading'
    try {
      const list = await readBoard(scope)
      if (!signal.aborted) {
        rows.value = list
        status.value = undefined
      }
    } catch (error) {
      if (!signal.aborted) status.value = jobError(error)
    }
  },
  { immediate: true, flush: 'sync' },
)
async function openRequests() {
  const ctx = scope
  if (!ctx || busy.value || draft.value) return
  busy.value = true
  feedback.value = ''
  decisionFailed.value = false
  try {
    const list = await pendingWithdrawals(ctx)
    if (!ctx.signal.aborted) requests.value = list
  } catch {
    if (!ctx.signal.aborted) feedback.value = 'Rückgaben nicht verfügbar.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function decide(row: WithdrawalCase, approve: boolean, reason: string) {
  const ctx = scope
  if (!ctx || busy.value || !requests.value?.items.includes(row)) return
  const signature = JSON.stringify([row.id, approve, reason.trim()])
  if (decision?.signature !== signature) decision = { signature, key: crypto.randomUUID() }
  busy.value = true
  decisionFailed.value = false
  try {
    await decideWithdrawal(ctx, row, approve, reason, decision.key)
    if (ctx.signal.aborted) return
    feedback.value = approve ? 'Rückgabe genehmigt.' : 'Rückgabe abgelehnt.'
    reload.value++
  } catch {
    if (!ctx.signal.aborted) decisionFailed.value = true
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function move(card: Offer, target: string) {
  if (
    !scope ||
    busy.value ||
    draft.value ||
    !rows.value.includes(card) ||
    card.status === target ||
    target === 'filled'
  )
    return
  draft.value = moveRequest(card, target, previous)
  drag.value = undefined
  feedback.value = failed.value = ''
}
async function confirm() {
  const selected = draft.value
  const ctx = scope
  if (!ctx || ctx.signal.aborted || !selected || busy.value) return
  previous = selected
  busy.value = true
  failed.value = ''
  try {
    await transition(ctx, selected)
    if (ctx.signal.aborted) return
    feedback.value = selected.offer.title + ' · ' + jobStatus[selected.target]
    reload.value++
  } catch (error) {
    if (ctx.signal.aborted) return
    if (jobError(error) === 'denied') {
      rows.value = []
      draft.value = undefined
      status.value = 'denied'
    } else failed.value = 'Änderung nicht bestätigt. Bitte prüfe die aktuelle Version.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
watch(
  [session, authenticated],
  () => {
    query.value = feedback.value = ''
  },
  { flush: 'sync' },
)
</script>
<template>
  <JobAppeals v-if="appeals" />
  <JobBoardTarget v-else-if="targeted" :key="route.fullPath" />
  <div v-else class="flex items-start gap-5">
    <section class="min-w-0 flex-1 space-y-4">
      <JobBoardHeader
        v-model:query="query"
        :show-actions="!status"
        :busy="busy"
        :has-draft="!!draft"
        :loading="status === 'loading'"
        @open-requests="openRequests"
        @reload="reload++"
      />
      <Alert v-if="feedback" tone="success">{{ feedback }}</Alert>
      <AsyncState v-if="status" :state="status" @retry="reload++" />
      <div v-else class="grid min-w-0 gap-4 md:grid-cols-2 2xl:grid-cols-4">
        <JobBoardColumn
          v-for="column in columns"
          :key="column"
          :status="column"
          :cards="grouped[column]"
          :busy="busy || !!draft"
          :drag="drag"
          @move="move"
          @drag="drag = $event"
          @drop="drag && move(drag, $event)"
        />
      </div>
    </section>
    <JobWithdrawals
      v-if="requests"
      :items="requests.items"
      :limited="requests.limited"
      :busy="busy"
      :failed="decisionFailed"
      @decide="decide"
      @close="requests = undefined"
    />
    <JobMoveInspector
      :draft="draft"
      :busy="busy"
      :failed="failed"
      @close="draft = undefined"
      @reload="reload++"
      @confirm="confirm"
    />
  </div>
</template>
