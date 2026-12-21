<script setup lang="ts">
import { useRoute } from '#app'
import { RouterLink } from 'vue-router'
import JobBoardTarget from '~/components/templates/JobBoardTarget.vue'
import JobAppeals from '~/components/templates/JobAppeals.vue'
import { computed, ref, shallowRef, watch } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import JobWithdrawals from '~/components/organisms/JobWithdrawals.vue'
import JobBoardColumn from '~/components/organisms/JobBoardColumn.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  readBoard,
  pendingWithdrawals,
  decideWithdrawal,
  type WithdrawalCase,
  transition,
  columns,
  moveRequest,
  type Offer,
  type Move,
  type BoardContext,
} from '~/lib/job-board'
import { jobStatus, jobError, type JobError } from '~/lib/jobs'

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
      <header class="flex flex-wrap items-center gap-2">
        <SearchField
          v-model="query"
          class="min-w-36 flex-1"
          label="Auftrag suchen"
          placeholder="Auftrag suchen"
        />
        <Button v-if="!status" variant="outline" as-child
          ><RouterLink :to="{ query: { view: 'appeals' } }">Einsprüche</RouterLink></Button
        >
        <Button v-if="!status" variant="outline" :disabled="busy || !!draft" @click="openRequests"
          >Rückgaben prüfen</Button
        >
        <Button
          size="icon"
          variant="outline"
          :disabled="busy || status === 'loading'"
          aria-label="Board aktualisieren"
          @click="reload++"
          ><RefreshCw aria-hidden="true"
        /></Button>
      </header>
      <p v-if="feedback" role="status" class="text-sm">{{ feedback }}</p>
      <AsyncState v-if="status" :state="status" @retry="reload++" />
      <div v-else class="grid min-w-0 gap-3 md:grid-cols-2 2xl:grid-cols-4">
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
    <DetailInspector
      :open="!!draft"
      title="Statusänderung prüfen"
      @update:open="!$event && !busy && (draft = undefined)"
    >
      <template v-if="draft">
        <h3 class="font-medium wrap-anywhere">{{ draft.offer.title }}</h3>
        <p class="text-sm">
          Version {{ draft.offer.version }} · {{ jobStatus[draft.offer.status] }} →
          {{ jobStatus[draft.target] }}
        </p>
        <p v-if="draft.target === 'published'" class="text-sm">
          Nach der Veröffentlichung können berechtigte Lehrkräfte diesen Auftrag sehen und annehmen.
        </p>
        <p v-if="failed" role="alert">{{ failed }}</p>
        <Button v-if="failed" variant="outline" @click="reload++">Board neu laden</Button>
        <Button :disabled="busy" @click="confirm">{{
          draft.target === 'published' ? 'Auftrag veröffentlichen' : 'Status ändern'
        }}</Button>
        <Button variant="ghost" :disabled="busy" @click="draft = undefined">Abbrechen</Button>
      </template>
    </DetailInspector>
  </div>
</template>
