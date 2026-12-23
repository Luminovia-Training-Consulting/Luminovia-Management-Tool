<script setup lang="ts">
import { computed, ref, onScopeDispose, defineAsyncComponent, watch } from 'vue'
import { useRouter, useState } from '#app'
import { SlidersHorizontal, Wallet } from 'lucide-vue-next'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { hasAdminAccess } from '~/lib/navigation'
import {
  assignmentPreview,
  displayedPanels,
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
const { capabilities } = useInstallation()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles(() => !hasAdminAccess(permissions.value))
const actor = computed(() => session.value?.user.id ?? '')
const greeting = computed(() => {
  const meta = session.value?.user.user_metadata
  const raw =
    typeof meta?.display_name === 'string'
      ? meta.display_name
      : typeof meta?.full_name === 'string'
        ? meta.full_name
        : ''
  const first = raw.trim().split(/\s+/)[0]
  return first ? `Schön, dass du da bist, ${first}.` : 'Schön, dass du da bist.'
})
// Navigation away immediately after login must not start a fleet of private reads.
const settled = ref(false)
const delay = setTimeout(() => {
  settled.value = true
}, 180)
onScopeDispose(() => clearTimeout(delay))
const { request, online, refresh } = useScopedRpc(() => settled.value)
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
)
const {
  value: layout,
  state: layoutState,
  reload: retryLayout,
} = useScopedRead(request, () => actor.value, readLayout, 120_000)
watch(
  [request, () => scope.value?.teaching],
  () => {
    showMonth.value = true
  },
  { flush: 'sync' },
)
const panels = computed(() => (scope.value && layout.value ? displayedPanels(scope.value, layout.value) : []))
const {
  value: summary,
  state: summaryState,
  reload: retrySummary,
} = useScopedRead(
  request,
  () => {
    const s = scope.value
    return s?.summary ? [actor.value, s.teaching, s.company, s.manage].join('/') : ''
  },
  (rpc) => readDashboard(rpc, scope.value!),
  60_000,
)
const {
  value: feeMap,
  state: feeState,
  reload: retryFees,
} = useScopedRead(
  request,
  () => (scope.value?.teaching ? missingFees(summary.value).join(',') : ''),
  (rpc, ids) => readFees(rpc, actor.value, ids.split(',')),
  60_000,
)
const {
  value: next,
  state: stepState,
  reload: retryStep,
} = useScopedRead(
  request,
  () => (scope.value?.teaching ? summary.value?.next_assignments[0]?.job.id || '' : ''),
  readNextStep,
  60_000,
)
const dates = computed(() => (summary.value ? assignmentPreview(summary.value, feeMap.value) : []))
const hasSide = computed(() =>
  Boolean(summary.value && scope.value && (dates.value.length || summary.value.suggestions.length)),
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
        !settled ||
        (!scope && scopeState === 'loading') ||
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
    <AsyncState v-else-if="!scope" :state="scopeState" @retry="refresh" />
    <OverviewMetrics v-else-if="summary" :company="scope.company" :summary="summary" />
    <AsyncState v-else-if="scope.summary" :state="summaryState" @retry="retrySummary" />
    <DashboardQuickActions
      v-if="scope && (scope.company || scope.teaching)"
      :company="scope.company"
      :teaching="scope.teaching"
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
