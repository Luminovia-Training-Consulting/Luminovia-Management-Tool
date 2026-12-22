<script setup lang="ts">
import { computed, ref, onScopeDispose, defineAsyncComponent, watch } from 'vue'
import { SlidersHorizontal, Wallet } from 'lucide-vue-next'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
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
import OverviewMetrics from '~/components/molecules/OverviewMetrics.vue'
import DashboardFollowups from '~/components/molecules/DashboardFollowups.vue'
import ParticipantOverviewPanel from '~/components/templates/ParticipantOverviewPanel.vue'
import Button from '~/components/ui/Button.vue'
import Skeleton from '~/components/ui/Skeleton.vue'
import Agenda from '~/components/templates/Agenda.vue'
import TeachingDayPanel from '~/components/templates/TeachingDayPanel.vue'

import Disclosure from '~/components/ui/Disclosure.vue'
const PersonalMonthPanel = defineAsyncComponent(() => import('./PersonalMonthPanel.vue'))
const showMonth = ref(false)
const { capabilities } = useInstallation()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles(() => !hasAdminAccess(permissions.value))
const actor = computed(() => session.value?.user.id ?? '')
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
    showMonth.value = false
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
const hasSide = computed(() => dates.value.length || summary.value?.suggestions.length)
const showParticipantOverview = computed(() => Boolean(roles.value.includes('participant')))
const day = new Intl.DateTimeFormat('de-DE', { dateStyle: 'full' }).format(new Date())
</script>
<template>
  <div class="mx-auto grid min-w-0 max-w-screen-2xl gap-5">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-xl font-semibold tracking-tight sm:text-2xl">{{ day }}</h2>
      <Button variant="ghost" size="sm" as-child
        ><NuxtLink to="/settings"><SlidersHorizontal aria-hidden="true" />Ansicht anpassen</NuxtLink></Button
      >
    </header>
    <div v-if="!online" role="status" class="rounded-lg border bg-card p-4 text-sm">
      Keine Verbindung. Die Übersicht wird nach dem Verbinden aktualisiert.
    </div>
    <div
      v-else-if="
        !settled ||
        (!scope && scopeState === 'loading') ||
        (scope?.summary && !summary && summaryState === 'loading')
      "
      role="status"
      class="grid grid-cols-3 gap-2 sm:gap-3"
    >
      <span class="sr-only">Übersicht wird geladen</span>
      <Skeleton v-for="i in 3" :key="i" class="h-28 rounded-xl xl:h-20" />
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
    <Disclosure
      v-if="scope?.teaching && request"
      v-model:open="showMonth"
      label="Mein Monat · Stunden und Honorare"
    >
      <template #icon><Wallet aria-hidden="true" class="text-primary" /></template>
      <PersonalMonthPanel v-if="showMonth" :request="request" />
    </Disclosure>
    <template v-for="panel in panels" :key="panel">
      <TeachingDayPanel v-if="request && panel === 'teaching_day'" :request="request" />
      <DashboardFollowups
        v-if="panel === 'followups' && scope && summary?.management"
        :counts="summary.management"
        :company="scope.company"
      />
    </template>
    <div
      class="grid min-w-0 items-start gap-5"
      :class="{ 'xl:grid-cols-[minmax(0,1.8fr)_minmax(18rem,1fr)]': hasSide }"
    >
      <div class="min-w-0"><Agenda compact /></div>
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
