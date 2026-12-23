<script setup lang="ts">
import { useRoute } from '#app'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobBoardColumn from '~/components/organisms/JobBoardColumn.vue'
import JobBoardHeader from '~/components/organisms/JobBoardHeader.vue'
import JobWithdrawals from '~/components/organisms/JobWithdrawals.vue'
import Alert from '~/components/ui/Alert.vue'
import Select from '~/components/ui/Select.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { coursePageSize, courseRequest } from '~/lib/course-library'
import {
  boardPageLimit,
  columns,
  decideWithdrawal,
  moveRequest,
  pendingWithdrawals,
  readBoard,
  readBoardPage,
  transition,
  type BoardContext,
  type BoardLecturer,
  type Move,
  type Offer,
  type WithdrawalCase,
} from '~/lib/job-board'
import { jobError, jobStatus, type JobError } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'

const JobMoveInspector = defineAsyncComponent(() => import('~/components/organisms/JobMoveInspector.vue'))
const JobAppeals = defineAsyncComponent(() => import('~/components/templates/JobAppeals.vue'))
const JobBoardTarget = defineAsyncComponent(() => import('~/components/templates/JobBoardTarget.vue'))

const runLecturersSchema = z.array(
  z.object({
    id: z.string(),
    created_at: z.string(),
    jobs: z.array(
      z.object({
        id: z.string(),
        job_claims: z
          .array(
            z.object({
              status: z.string().optional(),
              profiles: z.object({ display_name: z.string() }).nullable().optional(),
            }),
          )
          .optional(),
      }),
    ),
  }),
)

const route = useRoute()
const targeted = computed(() => 'job' in route.query || 'withdrawal' in route.query)
const appeals = computed(() => route.query.view === 'appeals')
const client = usePortal()
const { session, authenticated, permissions } = usePortalAuth()
const rows = shallowRef<Offer[]>([])
const lecturersByJob = shallowRef<ReadonlyMap<string, string[]>>(new Map())
const boardLecturers = shallowRef<BoardLecturer[]>([])
const query = ref('')
const debouncedQuery = ref('')
const selectedLecturer = ref('all')
const hasMore = ref(false)
const nextCursor = shallowRef<{ at: string; id: string }>()
const loadingMore = ref(false)
const paginated = ref(false)
const baseComplete = ref(false)
const serverFilterActive = ref(false)
let searchTimer: ReturnType<typeof setTimeout> | undefined
let loadMoreController: AbortController | undefined

const searchIndex = computed(() =>
  rows.value.map((row) => ({
    row,
    titleLower: row.title.toLocaleLowerCase('de'),
    lecturersLower: [
      ...row.assigned_lecturers.map((person) => person.name.toLocaleLowerCase('de')),
      ...(lecturersByJob.value.get(row.id) ?? []).map((name) => name.toLocaleLowerCase('de')),
    ],
  })),
)

const grouped = computed(() => {
  const result: Record<Offer['status'], Offer[]> = { draft: [], published: [], filled: [], archived: [] }
  const needle = query.value.trim().toLocaleLowerCase('de')
  const lecturerFilter = selectedLecturer.value
  for (const { row, titleLower, lecturersLower } of searchIndex.value) {
    const matchesQuery =
      !needle || titleLower.includes(needle) || lecturersLower.some((name) => name.includes(needle))
    const matchesLecturer =
      lecturerFilter === 'all' || row.assigned_lecturers.some((person) => person.id === lecturerFilter)
    if (matchesQuery && matchesLecturer) result[row.status].push(row)
  }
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
const filterReload = ref(0)
let scope: BoardContext | undefined
let previous: Move | undefined

async function enrichLegacyLecturers(ctx: BoardContext) {
  if (!client) return
  try {
    const map = new Map<string, string[]>()
    let cursor: { id: string; created_at: string } | undefined
    for (let pageIndex = 0; pageIndex < 4; pageIndex++) {
      const raw = await sessionRequest(
        client,
        ctx.session,
        'course_library',
        { ...courseRequest(ctx.session.user.id, cursor, true), metadata: false },
        ctx.signal,
      )
      if (ctx.signal.aborted) break
      const parsed = runLecturersSchema.safeParse(raw)
      if (!parsed.success) break
      for (const run of parsed.data) {
        for (const job of run.jobs) {
          const names = (job.job_claims ?? [])
            .filter((claim) => !claim.status || claim.status === 'confirmed')
            .map((claim) => claim.profiles?.display_name?.trim() ?? '')
            .filter(Boolean)
          if (names.length) {
            const existing = map.get(job.id) ?? []
            map.set(job.id, [...new Set([...existing, ...names])])
          }
        }
      }
      if (parsed.data.length < coursePageSize) break
      const last = parsed.data.at(-1)
      if (!last) break
      cursor = { id: last.id, created_at: last.created_at }
    }
    if (!ctx.signal.aborted) lecturersByJob.value = map
  } catch {
    // Best-effort enrichment; keep board usable without course_library access or in mocks.
  }
}

watch(query, (term) => {
  if (searchTimer) clearTimeout(searchTimer)
  const normalized = term.trim()
  if (!normalized) {
    if (debouncedQuery.value) {
      debouncedQuery.value = ''
      if (paginated.value && !(baseComplete.value && !serverFilterActive.value)) filterReload.value++
    }
    return
  }
  searchTimer = setTimeout(() => {
    if (debouncedQuery.value !== normalized) {
      debouncedQuery.value = normalized
      if (paginated.value && !(baseComplete.value && !serverFilterActive.value)) filterReload.value++
    }
  }, 250)
})

watch(selectedLecturer, () => {
  if (paginated.value && !(baseComplete.value && !serverFilterActive.value)) filterReload.value++
})

watch(
  [
    session,
    authenticated,
    () => permissions.value.includes('jobs.manage'),
    reload,
    filterReload,
    appeals,
    targeted,
  ],
  async ([, , , currentReload], previousValues, cleanup) => {
    const controller = new AbortController()
    cleanup(() => {
      controller.abort()
      loadMoreController?.abort()
      loadMoreController = undefined
    })
    const { signal } = controller
    const keepFacets =
      previousValues !== undefined &&
      previousValues[0] === session.value &&
      previousValues[1] === authenticated.value &&
      previousValues[3] === currentReload &&
      previousValues[5] === appeals.value &&
      previousValues[6] === targeted.value
    scope = undefined
    requests.value = decision = undefined
    decisionFailed.value = false
    rows.value = []
    lecturersByJob.value = new Map()
    if (!keepFacets) {
      boardLecturers.value = []
      baseComplete.value = false
      serverFilterActive.value = false
    }
    hasMore.value = false
    nextCursor.value = undefined
    loadingMore.value = false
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
    const hasServerFilter = Boolean(debouncedQuery.value || selectedLecturer.value !== 'all')
    try {
      try {
        const page = await readBoardPage(scope, {
          limit: boardPageLimit,
          search: debouncedQuery.value || null,
          lecturer_id: selectedLecturer.value === 'all' ? null : selectedLecturer.value,
        })
        if (signal.aborted) return
        paginated.value = true
        rows.value = page.items
        hasMore.value = page.has_more
        if (!hasServerFilter) {
          serverFilterActive.value = false
          baseComplete.value = !page.has_more
        } else {
          serverFilterActive.value = true
          baseComplete.value = false
        }
        nextCursor.value =
          page.has_more && page.next_before_at && page.next_before_id
            ? { at: page.next_before_at, id: page.next_before_id }
            : undefined
        if (page.lecturers.length || !keepFacets) boardLecturers.value = page.lecturers
        status.value = undefined
      } catch {
        if (signal.aborted) return
        // Graceful fallback when running against an older backend or mock that only stubs job_board.
        paginated.value = false
        baseComplete.value = false
        serverFilterActive.value = false
        hasMore.value = false
        nextCursor.value = undefined
        const list = await readBoard(scope)
        if (!signal.aborted) {
          rows.value = list
          status.value = undefined
          void enrichLegacyLecturers(scope)
        }
      }
    } catch (error) {
      if (!signal.aborted) status.value = jobError(error)
    }
  },
  { immediate: true, flush: 'sync' },
)

async function loadMore() {
  const ctx = scope
  const cursor = nextCursor.value
  if (!ctx || !paginated.value || !hasMore.value || !cursor || loadingMore.value || busy.value) return
  loadMoreController?.abort()
  const controller = new AbortController()
  loadMoreController = controller
  loadingMore.value = true
  try {
    const page = await readBoardPage(
      { ...ctx, signal: AbortSignal.any([ctx.signal, controller.signal]) },
      {
        limit: boardPageLimit,
        before_at: cursor.at,
        before_id: cursor.id,
        search: debouncedQuery.value || null,
        lecturer_id: selectedLecturer.value === 'all' ? null : selectedLecturer.value,
      },
    )
    if (controller.signal.aborted || ctx.signal.aborted) return
    const existing = new Set(rows.value.map((row) => row.id))
    const appended = page.items.filter((row) => !existing.has(row.id))
    rows.value = [...rows.value, ...appended]
    hasMore.value = page.has_more
    if (!serverFilterActive.value && !page.has_more) baseComplete.value = true
    nextCursor.value =
      page.has_more && page.next_before_at && page.next_before_id
        ? { at: page.next_before_at, id: page.next_before_id }
        : undefined
  } catch {
    if (!controller.signal.aborted && !ctx.signal.aborted) hasMore.value = false
  } finally {
    if (loadMoreController === controller) {
      loadMoreController = undefined
      loadingMore.value = false
    }
  }
}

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
    if (searchTimer) clearTimeout(searchTimer)
    query.value = debouncedQuery.value = feedback.value = ''
    selectedLecturer.value = 'all'
  },
  { flush: 'sync' },
)
onScopeDispose(() => {
  if (searchTimer) clearTimeout(searchTimer)
  loadMoreController?.abort()
})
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
      <div
        v-if="!status && (paginated || boardLecturers.length)"
        class="flex flex-wrap items-center justify-between gap-3"
      >
        <div v-if="boardLecturers.length" class="w-full max-w-xs">
          <Select v-model="selectedLecturer" aria-label="Dozent filtern">
            <option value="all">Alle Dozenten</option>
            <option v-for="person in boardLecturers" :key="person.id" :value="person.id">
              {{ person.display_name }}
            </option>
          </Select>
        </div>
        <span
          v-if="paginated"
          class="rounded-full bg-card/80 px-3 py-1.5 text-xs font-semibold tabular-nums text-muted-foreground ring-1 ring-hairline/80"
          aria-live="polite"
        >
          {{ rows.length }} Aufträge geladen{{ hasMore ? ' · weitere beim Scrollen' : '' }}
        </span>
      </div>
      <Alert v-if="feedback" tone="success">{{ feedback }}</Alert>
      <AsyncState v-if="status" :state="status" @retry="reload++" />
      <template v-else>
        <div class="grid min-w-0 gap-4 md:grid-cols-2 2xl:grid-cols-4">
          <JobBoardColumn
            v-for="column in columns"
            :key="column"
            :status="column"
            :cards="grouped[column]"
            :busy="busy || !!draft"
            :drag="drag"
            :lecturers="lecturersByJob"
            @move="move"
            @drag="drag = $event"
            @drop="drag && move(drag, $event)"
          />
        </div>
        <AsyncState v-if="loadingMore" state="loading" />
        <InfiniteSentinel v-if="hasMore && !loadingMore" @visible="loadMore" />
      </template>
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
