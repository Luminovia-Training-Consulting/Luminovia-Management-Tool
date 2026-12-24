<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { useRouter, useState } from '#app'
import { Bell, SlidersHorizontal, Wallet } from 'lucide-vue-next'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import { formatCurrencyDe, getDateTimeFormatter } from '~/lib/format-cache'
import { hasAdminAccess } from '~/lib/navigation'
import { readProfile } from '~/lib/profile'
import { peekCached, scopedCacheKey, swrRead } from '~/lib/query-cache'
import { accessDenied } from '~/lib/scoped-rpc'
import {
  assignmentPreview,
  displayedPanels,
  invalidateDashboardCache,
  missingFees,
  readDashboard,
  readFees,
  readFinancialSummary,
  readLayout,
  readNextStep,
  readScope,
  type DashboardFinancialSummaryRow,
} from '~/lib/dashboard'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AssignmentPreview from '~/components/organisms/AssignmentPreview.vue'
import DashboardQuickActions from '~/components/molecules/DashboardQuickActions.vue'
import OverviewSearch from '~/components/molecules/OverviewSearch.vue'
import OverviewMetrics from '~/components/molecules/OverviewMetrics.vue'
import DashboardFollowups from '~/components/molecules/DashboardFollowups.vue'
import Button from '~/components/ui/Button.vue'
import Skeleton from '~/components/ui/Skeleton.vue'
import Agenda from '~/components/templates/Agenda.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
const ParticipantOverviewPanel = defineAsyncComponent(
  () => import('~/components/templates/ParticipantOverviewPanel.vue'),
)
const TeachingDayPanel = defineAsyncComponent(() => import('~/components/templates/TeachingDayPanel.vue'))
const PersonalMonthPanel = defineAsyncComponent(() => import('./PersonalMonthPanel.vue'))
const showMonth = ref(true)
const showFinance = ref(false)
const financeRows = shallowRef<DashboardFinancialSummaryRow[]>()
const financeState = ref<'idle' | 'loading' | 'unavailable' | 'denied'>('idle')
const client = usePortal()
const { capabilities } = useInstallation()
const { session, permissions } = usePortalAuth()
const { unreadCount } = useUnreadNotifications()
const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles(() => true)
const actor = computed(() => session.value?.user.id ?? '')
const metaDisplayName = computed(() => {
  const meta = session.value?.user.user_metadata
  if (typeof meta?.display_name === 'string' && meta.display_name.trim()) return meta.display_name.trim()
  if (typeof meta?.full_name === 'string' && meta.full_name.trim()) return meta.full_name.trim()
  return ''
})
const profileName = ref('')
watch(
  [actor, metaDisplayName],
  ([userId, metaName], _, cleanup) => {
    profileName.value = ''
    if (!userId || metaName || !client || !session.value) return
    const key = scopedCacheKey(userId, 'dashboard:profile')
    const cached = peekCached<string>(key)
    if (cached) profileName.value = cached
    let active = true
    cleanup(() => {
      active = false
    })
    const currentSession = session.value
    void swrRead(
      key,
      120_000,
      async (signal) => {
        const profile = await readProfile(client, currentSession, signal)
        const name = profile.display_name.trim()
        if (!name) throw new Error('empty_profile_name')
        return name
      },
      (fresh) => {
        if (active) profileName.value = fresh
      },
    )
      .then((name) => {
        if (active) profileName.value = name
      })
      .catch(() => {
        // Keep generic greeting without caching transient profile errors.
      })
  },
  { immediate: true, flush: 'sync' },
)
const greeting = computed(() => {
  const raw = metaDisplayName.value || profileName.value
  const first = raw.trim().split(/\s+/)[0]
  return first ? `Schön, dass du da bist, ${first}.` : 'Schön, dass du da bist.'
})
const { request, online, refresh } = useScopedRpc()
const { value: scope, state: scopeState } = useScopedRead(
  request,
  () => (actor.value && (hasAdminAccess(permissions.value) || rolesLoaded.value) ? actor.value : ''),
  (rpc, id) =>
    readScope(
      rpc,
      id,
      permissions.value.includes('jobs.manage'),
      rolesLoaded.value ? roles.value : undefined,
    ),
  60_000,
  { cacheKey: 'dashboard:scope' },
)
const {
  value: layout,
  state: layoutState,
  reload: retryLayout,
} = useScopedRead(request, () => actor.value, readLayout, 120_000, {
  cacheKey: 'dashboard:layout',
  ttlMs: 0,
})
watch(
  [request, () => scope.value?.teaching],
  () => {
    showMonth.value = true
  },
  { flush: 'sync' },
)
const financeKindLabels: Record<DashboardFinancialSummaryRow['kind'], string> = {
  platform: 'Plattform',
  client: 'Unternehmen',
  lecturer: 'Dozenten',
}
async function loadFinancialOverview(force = false) {
  const rpc = request.value
  const uid = actor.value
  if (!rpc || !uid || (!scope.value?.staff && !hasAdminAccess(permissions.value))) return
  if (!force && financeRows.value !== undefined) return
  financeState.value = 'loading'
  try {
    const rows = await readFinancialSummary(rpc, uid, (fresh) => {
      if (actor.value === uid) financeRows.value = fresh
    })
    if (actor.value === uid) {
      financeRows.value = rows
      financeState.value = 'idle'
    }
  } catch (err) {
    if (actor.value === uid) {
      financeState.value = accessDenied(err) ? 'denied' : 'unavailable'
    }
  }
}
watch(showFinance, (open) => {
  if (open) void loadFinancialOverview()
})
watch(actor, () => {
  showFinance.value = false
  financeRows.value = undefined
  financeState.value = 'idle'
})
const panels = computed(() => (scope.value && layout.value ? displayedPanels(scope.value, layout.value) : []))
const {
  value: summary,
  state: summaryState,
  reload: reloadSummary,
} = useScopedRead(
  request,
  () => {
    const s = scope.value
    return s?.summary ? [actor.value, s.teaching, s.company, s.manage].join('/') : ''
  },
  (rpc) => readDashboard(rpc, scope.value!),
  60_000,
  { cacheKey: 'dashboard:summary' },
)
function retrySummary() {
  invalidateDashboardCache(actor.value, 'summary')
  reloadSummary()
}
const {
  value: feeMap,
  state: feeState,
  reload: reloadFees,
} = useScopedRead(
  request,
  () => (scope.value?.teaching ? missingFees(summary.value).join(',') : ''),
  (rpc, ids) => readFees(rpc, actor.value, ids.split(',')),
  60_000,
  { cacheKey: 'dashboard:fees' },
)
function retryFees() {
  invalidateDashboardCache(actor.value, 'fees')
  reloadFees()
}
const {
  value: next,
  state: stepState,
  reload: reloadStep,
} = useScopedRead(
  request,
  () => (scope.value?.teaching ? summary.value?.next_assignments[0]?.job.id || '' : ''),
  (rpc, jobId) => readNextStep(rpc, jobId),
  60_000,
  { cacheKey: 'dashboard:next' },
)
function retryStep() {
  invalidateDashboardCache(actor.value, 'next')
  reloadStep()
}
const dates = computed(() => (summary.value ? assignmentPreview(summary.value, feeMap.value) : []))
const hasSide = computed(() =>
  Boolean(summary.value && scope.value && (dates.value.length || summary.value.suggestions.length)),
)
const showStaffFinance = computed(() =>
  Boolean(request.value && actor.value && (scope.value?.staff || hasAdminAccess(permissions.value))),
)
const showParticipantOverview = computed(() => Boolean(roles.value.includes('participant')))
const router = useRouter()
const pendingSearch = useState<string>('portal-header-search', () => '')
const portalSearch = computed(() => Boolean(capabilities.value && !capabilities.value.academy))
function search(term: string) {
  pendingSearch.value = term
  void router.push('/search')
}
const day = getDateTimeFormatter('de-DE', { dateStyle: 'full' }).format(new Date())
</script>
<template>
  <div class="mx-auto grid min-w-0 max-w-screen-2xl gap-5">
    <PageHeader
      accent="blue"
      :level="2"
      :eyebrow="day"
      :title="greeting"
      description="Kurse, Aufträge und Zusammenarbeit – dein Überblick für heute."
    >
      <template #actions>
        <Button v-if="unreadCount > 0" variant="outline" shape="pill" size="sm" as-child>
          <NuxtLink to="/notifications"
            ><Bell aria-hidden="true" /><span class="tabular-nums">{{ unreadCount }}</span>
            ungelesen</NuxtLink
          >
        </Button>
        <Button variant="tinted" shape="pill" size="sm" as-child
          ><NuxtLink to="/settings"
            ><SlidersHorizontal aria-hidden="true" />Ansicht anpassen</NuxtLink
          ></Button
        >
      </template>
    </PageHeader>
    <OverviewSearch v-if="portalSearch" @submit="search" />
    <div v-if="!online" role="status" class="rounded-2xl border bg-card p-4 text-sm">
      Keine Verbindung. Die Übersicht wird nach dem Verbinden aktualisiert.
    </div>
    <div
      v-else-if="
        (!scope && !rolesError && scopeState === 'loading') ||
        (scope?.summary && !summary && summaryState === 'loading')
      "
      role="status"
      class="grid grid-cols-2 gap-3 sm:grid-cols-3"
    >
      <span class="sr-only">Übersicht wird geladen</span>
      <Skeleton
        v-for="i in 3"
        :key="i"
        class="h-28 rounded-2xl"
        :class="i === 3 && 'col-span-2 sm:col-span-1'"
      />
    </div>
    <AsyncState v-else-if="!scope && rolesError" :state="rolesError" @retry="retryRoles" />
    <AsyncState v-else-if="!scope" :state="scopeState" @retry="refresh" />
    <OverviewMetrics v-else-if="summary" :company="scope.company" :summary="summary" />
    <AsyncState v-else-if="scope.summary" :state="summaryState" @retry="retrySummary" />
    <DashboardQuickActions
      v-if="scope && (scope.company || scope.teaching || scope.manage || scope.staff)"
      :company="scope.company"
      :teaching="scope.teaching"
      :manage="scope.manage || scope.staff"
      :lms="Boolean(capabilities?.lms)"
    />
    <ParticipantOverviewPanel v-if="showParticipantOverview" />
    <AsyncState
      v-if="request && !layout && layoutState !== 'loading'"
      :state="layoutState"
      :message="
        layoutState === 'unavailable' ? 'Persönliche Ansicht konnte nicht geladen werden.' : undefined
      "
      @retry="retryLayout"
    />
    <Card v-if="scope?.teaching && request" accent="lilac" surface="tile" class="p-4">
      <Disclosure v-model:open="showMonth" label="Mein Monat · Stunden und Honorare">
        <template #icon><Wallet aria-hidden="true" class="text-tone" /></template>
        <PersonalMonthPanel v-if="showMonth" :request="request" />
      </Disclosure>
    </Card>
    <Card v-if="showStaffFinance" accent="mint" surface="tile" class="p-4">
      <Disclosure v-model:open="showFinance" label="Finanzüberblick">
        <template #icon><Wallet aria-hidden="true" class="text-tone" /></template>
        <AsyncState
          v-if="financeState === 'loading' || financeState === 'denied' || financeState === 'unavailable'"
          :state="financeState"
          @retry="loadFinancialOverview(true)"
        />
        <AsyncState
          v-else-if="financeRows && !financeRows.length"
          state="empty"
          message="Keine Finanzdaten vorhanden."
        />
        <dl v-else-if="financeRows?.length" class="mt-2 grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-3">
          <div
            v-for="(row, index) in financeRows"
            :key="`${row.kind}-${row.currency}-${row.organisation_id ?? index}`"
            class="grid gap-0.5 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3.5 py-2.5"
          >
            <dt class="truncate text-xs text-muted-foreground">
              {{ row.organisation_name || financeKindLabels[row.kind] }} · {{ row.currency }}
            </dt>
            <dd class="font-display text-lg font-semibold tabular-nums">
              {{ formatCurrencyDe(row.amount, row.currency) }}
            </dd>
            <dd v-if="row.accepted_gross !== null" class="text-xs text-muted-foreground tabular-nums">
              Akzeptiert brutto: {{ formatCurrencyDe(row.accepted_gross, row.currency) }}
            </dd>
          </div>
        </dl>
      </Disclosure>
    </Card>
    <div
      class="grid min-w-0 gap-5"
      :class="hasSide ? 'items-start xl:grid-cols-[minmax(0,1.4fr)_minmax(18rem,1fr)]' : ''"
    >
      <div class="grid min-w-0 content-start gap-5">
        <template v-for="panel in panels" :key="panel">
          <TeachingDayPanel v-if="request && panel === 'teaching_day'" :request="request" />
          <DashboardFollowups
            v-if="panel === 'followups' && scope && summary?.management"
            :counts="summary.management"
            :company="scope.company"
          />
        </template>
        <Card accent="blue" surface="tile" class="min-w-0 p-4"><Agenda compact /></Card>
      </div>
      <AssignmentPreview
        v-if="summary && scope && hasSide"
        class="xl:sticky xl:top-20"
        :dates="dates"
        :summary="summary"
        :scope="scope"
        :next="next"
      >
        <template #warnings>
          <Button v-if="feeState === 'unavailable'" variant="link" size="sm" @click="retryFees"
            >Honorare neu laden</Button
          >
          <Button v-if="stepState === 'unavailable'" variant="link" size="sm" @click="retryStep"
            >Vorbereitung neu laden</Button
          >
        </template>
      </AssignmentPreview>
    </div>
  </div>
</template>
