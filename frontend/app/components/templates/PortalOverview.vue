<script setup lang="ts">
import { computed, defineAsyncComponent, h, ref, watch } from 'vue'
import { useRouter, useState } from '#app'
import { USkeleton } from '#components'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import { useOverviewAvailability } from '~/composables/overview/useOverviewAvailability'
import { useOverviewFeeds } from '~/composables/overview/useOverviewFeeds'
import {
  buildOverviewStaffActions,
  isOverviewGuestOnly,
} from '~/composables/overview/useOverviewStaffActions'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { hasAdminAccess } from '~/lib/navigation'
import { hasProfileDocuments } from '~/lib/profile'
import { portalCardClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
import {
  DASHBOARD_LAYOUT_TTL_MS,
  assignmentPreview,
  displayedPanels,
  invalidateDashboardCache,
  missingFees,
  readDashboard,
  readFees,
  readLayout,
  readNextStep,
  readScope,
} from '~/lib/dashboard'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AssignmentPreview from '~/components/organisms/AssignmentPreview.vue'
import DashboardQuickActions from '~/components/molecules/DashboardQuickActions.vue'
import OverviewFinanceSummaryCard from '~/components/organisms/OverviewFinanceSummaryCard.vue'
import OverviewHeroSection from '~/components/organisms/OverviewHeroSection.vue'
import OverviewStaffActionsCard from '~/components/organisms/OverviewStaffActionsCard.vue'
import OverviewTeachingStatusCard from '~/components/organisms/OverviewTeachingStatusCard.vue'
import OverviewUpcomingCoursesCard from '~/components/organisms/OverviewUpcomingCoursesCard.vue'
import DashboardFollowups from '~/components/molecules/DashboardFollowups.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'

const Agenda = defineAsyncComponent({
  loader: () => import('~/components/templates/Agenda.vue'),
  loadingComponent: { render: () => h(USkeleton, { class: 'h-48 w-full rounded-xl' }) },
})
const ParticipantOverviewPanel = defineAsyncComponent(
  () => import('~/components/templates/ParticipantOverviewPanel.vue'),
)
const TeachingDayPanel = defineAsyncComponent(() => import('~/components/templates/TeachingDayPanel.vue'))
const PersonalMonthPanel = defineAsyncComponent(() => import('./PersonalMonthPanel.vue'))

const showMonth = ref(true)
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
const isOperational = computed(
  () => hasAdminAccess(permissions.value) || (rolesLoaded.value && hasProfileDocuments(roles.value)),
)
const {
  value: layout,
  state: layoutState,
  reload: retryLayout,
} = useScopedRead(request, () => (isOperational.value ? actor.value : ''), readLayout, 120_000, {
  cacheKey: 'dashboard:layout',
  ttlMs: DASHBOARD_LAYOUT_TTL_MS,
})
watch([request, () => scope.value?.teaching], () => (showMonth.value = true), { flush: 'sync' })

const canReadFinancialSummary = computed(() =>
  Boolean(
    request.value &&
    actor.value &&
    (scope.value?.staff ||
      scope.value?.company ||
      permissions.value.includes('finance.gross.read') ||
      permissions.value.includes('finance.manage')),
  ),
)
const canReadUpcomingCourses = computed(() =>
  Boolean(
    actor.value && client && session.value && online.value && permissions.value.includes('courses.manage'),
  ),
)

const feeds = useOverviewFeeds({
  client,
  session,
  request,
  actor,
  metaDisplayName,
  canReadFinancialSummary,
  canReadUpcomingCourses,
})
const availability = useOverviewAvailability({
  client,
  session,
  actor,
  isTeaching: computed(() => Boolean(scope.value?.teaching)),
  online,
})
watch(actor, () => {
  feeds.resetFeeds()
  availability.resetAvailability()
})

const greeting = computed(() => {
  const first = (metaDisplayName.value || feeds.profileName.value).trim().split(/\s+/)[0]
  return first ? `Schön, dass du da bist, ${first}.` : 'Schön, dass du da bist.'
})
const isGuestOnly = computed(() => isOverviewGuestOnly(rolesLoaded.value, permissions.value, roles.value))
const staffActions = computed(() => buildOverviewStaffActions(permissions.value, roles.value, scope.value))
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
function retrySummary() {
  invalidateDashboardCache(actor.value, 'summary')
  reloadSummary()
}
function retryFees() {
  invalidateDashboardCache(actor.value, 'fees')
  reloadFees()
}
function retryStep() {
  invalidateDashboardCache(actor.value, 'next')
  reloadStep()
}
const dates = computed(() => (summary.value ? assignmentPreview(summary.value, feeMap.value) : []))
const hasSide = computed(() =>
  Boolean(summary.value && scope.value && (dates.value.length || summary.value.suggestions.length)),
)
const showParticipantOverview = computed(() => Boolean(roles.value.includes('participant')))
const agendaDefaultScope = computed<'personal' | 'courses'>(() =>
  scope.value?.company || (showParticipantOverview.value && !scope.value?.teaching && !scope.value?.staff)
    ? 'courses'
    : 'personal',
)
const router = useRouter()
const pendingSearch = useState<string>('portal-header-search', () => '')
const portalSearch = computed(() =>
  Boolean(
    capabilities.value &&
    !capabilities.value.academy &&
    (hasAdminAccess(permissions.value) || (rolesLoaded.value && !isGuestOnly.value)),
  ),
)
function search(term: string) {
  pendingSearch.value = term
  void router.push('/search')
}
const day = getDateTimeFormatter('de-DE', { dateStyle: 'full' }).format(new Date())
</script>
<template>
  <div class="mx-auto grid min-w-0 max-w-screen-2xl gap-5">
    <OverviewHeroSection
      :day="day"
      :greeting="greeting"
      :unread-count="unreadCount"
      :portal-search="portalSearch"
      :online="online"
      :scope="scope"
      :scope-state="scopeState"
      :roles-error="rolesError"
      :summary="summary"
      :summary-state="summaryState"
      @search="search"
      @retry-roles="retryRoles"
      @retry-scope="refresh"
      @retry-summary="retrySummary"
    />
    <OverviewTeachingStatusCard
      v-if="scope?.teaching"
      :today-available="availability.todayAvailable.value"
      :today-unavailable="availability.todayUnavailable.value"
      :availability-busy="availability.availabilityBusy.value"
      :availability-error="availability.availabilityError.value"
      :pending-substitutions="availability.pendingSubstitutions.value"
      :online="online"
      :lms-enabled="Boolean(capabilities?.lms)"
      @toggle-availability="availability.toggleTodayAvailability"
    />
    <DashboardQuickActions
      v-if="scope && (scope.company || scope.teaching)"
      :company="scope.company"
      :teaching="scope.teaching"
      :manage="false"
      :lms="Boolean(capabilities?.lms)"
      :permissions="permissions"
    />
    <OverviewStaffActionsCard v-if="staffActions.length" :actions="staffActions" />
    <ParticipantOverviewPanel v-if="showParticipantOverview" />
    <AsyncState
      v-if="isOperational && request && !layout && layoutState !== 'loading'"
      :state="layoutState"
      :message="
        layoutState === 'unavailable' ? 'Persönliche Ansicht konnte nicht geladen werden.' : undefined
      "
      @retry="retryLayout"
    />
    <UCard
      v-if="scope?.teaching && request"
      :class="portalCardClass({ accent: 'lilac', surface: 'tile' })"
      :ui="{ body: 'p-4' }"
    >
      <PortalDisclosure v-model:open="showMonth" label="Mein Monat · Stunden und Honorare">
        <template #icon
          ><UIcon name="i-lucide-wallet" aria-hidden="true" class="size-4 shrink-0 text-tone"
        /></template>
        <PersonalMonthPanel v-if="showMonth" :request="request" />
      </PortalDisclosure>
    </UCard>
    <OverviewFinanceSummaryCard
      v-if="canReadFinancialSummary"
      v-model:open="feeds.showFinance.value"
      :company-scope="Boolean(scope?.company)"
      :rows="feeds.financeRows.value"
      :state="feeds.financeState.value"
      @retry="feeds.loadFinancialOverview(true)"
    />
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
        <OverviewUpcomingCoursesCard
          v-if="canReadUpcomingCourses"
          :courses="feeds.upcomingCourses.value"
          :state="feeds.upcomingCoursesState.value"
          @retry="feeds.reloadUpcomingCourses"
        />
        <UCard
          v-if="(hasAdminAccess(permissions) || rolesLoaded) && !isGuestOnly"
          :class="cn(portalCardClass({ accent: 'blue', surface: 'tile' }), 'min-w-0')"
          :ui="{ body: 'min-w-0 p-4' }"
        >
          <Agenda v-if="scope" compact :default-scope="agendaDefaultScope" />
          <USkeleton v-else class="h-48 w-full rounded-xl" />
        </UCard>
        <UCard
          v-else-if="rolesError"
          :class="cn(portalCardClass({ accent: 'blue', surface: 'tile' }), 'min-w-0')"
          :ui="{ body: 'min-w-0 p-4' }"
        >
          <AsyncState
            :state="rolesError"
            message="Kalenderansicht konnte nicht geladen werden."
            @retry="retryRoles"
          />
        </UCard>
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
          <UButton
            v-if="feeState === 'unavailable'"
            color="primary"
            variant="link"
            size="sm"
            @click="retryFees"
          >
            Honorare neu laden
          </UButton>
          <UButton
            v-if="stepState === 'unavailable'"
            color="primary"
            variant="link"
            size="sm"
            @click="retryStep"
          >
            Vorbereitung neu laden
          </UButton>
        </template>
      </AssignmentPreview>
    </div>
  </div>
</template>
