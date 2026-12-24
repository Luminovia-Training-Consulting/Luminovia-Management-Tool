<script setup lang="ts">
import type { Component } from 'vue'
import { computed, defineAsyncComponent, h, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRouter, useState } from '#app'
import {
  ArrowLeftRight,
  ArrowRight,
  Bell,
  CalendarCheck2,
  CalendarX2,
  ChartColumn,
  Columns3,
  Gauge,
  GraduationCap,
  Inbox,
  LifeBuoy,
  ListTodo,
  ServerCog,
  SlidersHorizontal,
  UserCog,
  Wallet,
} from 'lucide-vue-next'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import {
  readMyAvailability,
  removeAvailability,
  saveAvailability,
  type AvailabilityEntry,
} from '~/lib/availability'
import { financeWorkspaceAccess } from '~/lib/finance-routes'
import { formatCurrencyDe, getDateTimeFormatter } from '~/lib/format-cache'
import { loadJobSubstitutions } from '~/lib/job-substitutions'
import { hasAdminAccess } from '~/lib/navigation'
import { readProfile } from '~/lib/profile'
import { peekPortalQuery, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import { accessDenied } from '~/lib/scoped-rpc'
import { toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
import {
  DASHBOARD_LAYOUT_TTL_MS,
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
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Skeleton from '~/components/ui/Skeleton.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'

type StaffAction = {
  to: string
  label: string
  shortLabel?: string
  description: string
  icon: Component
}

const Agenda = defineAsyncComponent({
  loader: () => import('~/components/templates/Agenda.vue'),
  loadingComponent: { render: () => h(Skeleton, { class: 'h-48 w-full rounded-xl' }) },
})
const ParticipantOverviewPanel = defineAsyncComponent(
  () => import('~/components/templates/ParticipantOverviewPanel.vue'),
)
const TeachingDayPanel = defineAsyncComponent(() => import('~/components/templates/TeachingDayPanel.vue'))
const PersonalMonthPanel = defineAsyncComponent(() => import('./PersonalMonthPanel.vue'))
const showMonth = ref(true)
const showFinance = ref(false)
const financeRows = shallowRef<DashboardFinancialSummaryRow[]>()
const financeState = ref<'idle' | 'loading' | 'unavailable' | 'denied'>('idle')
const pendingSubstitutions = ref(0)
const todayAvailability = shallowRef<AvailabilityEntry | null>(null)
const availabilityBusy = ref(false)
const availabilityError = ref('')
let lecturerWidgetController: AbortController | undefined
onScopeDispose(() => lecturerWidgetController?.abort())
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
    const key = portalDomainKey(userId, 'dashboard:profile')
    const cached = peekPortalQuery<string>(key)
    if (cached) profileName.value = cached
    let active = true
    cleanup(() => {
      active = false
    })
    const currentSession = session.value
    void swrPortalQuery(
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
  ttlMs: DASHBOARD_LAYOUT_TTL_MS,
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
const canReadFinancialSummary = computed(() =>
  Boolean(
    request.value &&
    actor.value &&
    (scope.value?.staff || scope.value?.company || hasAdminAccess(permissions.value)),
  ),
)
async function loadFinancialOverview(force = false) {
  const rpc = request.value
  const uid = actor.value
  if (!rpc || !uid || !canReadFinancialSummary.value) return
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
  pendingSubstitutions.value = 0
  todayAvailability.value = null
  availabilityError.value = ''
})

function todayBounds() {
  const now = new Date()
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0, 0)
  const end = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 23, 59, 59)
  return {
    fromIso: start.toISOString(),
    toIso: end.toISOString(),
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Berlin',
  }
}

watch(
  [actor, () => scope.value?.teaching, online],
  async ([uid, isTeaching, isOnline], _, cleanup) => {
    lecturerWidgetController?.abort()
    pendingSubstitutions.value = 0
    todayAvailability.value = null
    availabilityError.value = ''
    const currentSession = session.value
    if (!uid || !isTeaching || !isOnline || !client || !currentSession) return
    const controller = new AbortController()
    lecturerWidgetController = controller
    cleanup(() => controller.abort())
    const { fromIso, toIso } = todayBounds()
    const [subsResult, availResult] = await Promise.allSettled([
      loadJobSubstitutions(client, currentSession, controller.signal, null),
      readMyAvailability({ client, session: currentSession, signal: controller.signal }, fromIso, toIso),
    ])
    if (controller.signal.aborted) return
    if (subsResult.status === 'fulfilled') {
      pendingSubstitutions.value = subsResult.value.filter(
        (item) => item.status === 'pending' && item.can_accept,
      ).length
    }
    if (availResult.status === 'fulfilled') {
      todayAvailability.value = availResult.value[0] ?? null
    }
  },
  { immediate: true },
)

async function toggleTodayAvailability() {
  const currentSession = session.value
  if (!client || !currentSession || availabilityBusy.value) return
  availabilityBusy.value = true
  availabilityError.value = ''
  const controller = new AbortController()
  const ctx = { client, session: currentSession, signal: controller.signal }
  const { fromIso, toIso, zone } = todayBounds()
  try {
    const existing = todayAvailability.value
    if (existing?.kind === 'available') {
      await removeAvailability(ctx, existing.id, existing.version)
      todayAvailability.value = null
    } else if (existing) {
      await saveAvailability(ctx, {
        id: existing.id,
        version: existing.version,
        kind: 'available',
        starts_at: existing.starts_at,
        ends_at: existing.ends_at,
        time_zone: existing.time_zone || zone,
        notes: existing.notes,
        share_with_management: true,
      })
      const refreshed = await readMyAvailability(ctx, fromIso, toIso, true)
      todayAvailability.value = refreshed[0] ?? null
    } else {
      await saveAvailability(ctx, {
        kind: 'available',
        starts_at: fromIso,
        ends_at: toIso,
        time_zone: zone,
        notes: 'Über Übersicht als verfügbar markiert',
        share_with_management: true,
      })
      const refreshed = await readMyAvailability(ctx, fromIso, toIso, true)
      todayAvailability.value = refreshed[0] ?? null
    }
  } catch {
    availabilityError.value = 'Verfügbarkeit konnte nicht aktualisiert werden.'
  } finally {
    availabilityBusy.value = false
  }
}

const platformAccess = [
  'mail.settings.manage',
  'announcements.manage',
  'support.manage',
  'audit.read',
  'audit.activity.read',
  'users.manage',
] as const

const staffActions = computed<StaffAction[]>(() => {
  if (!scope.value?.manage) return []
  const perms = permissions.value
  const has = (p: string) => perms.includes(p)
  const list: StaffAction[] = []
  if (hasAdminAccess(perms)) {
    list.push({
      to: '/admin',
      label: 'Verwaltungsübersicht',
      shortLabel: 'Verwaltung',
      description: 'Zentrale Steuerung für Betrieb und Verzeichnis',
      icon: SlidersHorizontal,
    })
  }
  if (has('jobs.manage')) {
    list.push(
      {
        to: '/control-center',
        label: 'Leitstand',
        description: 'Tagesbetrieb, offene Anfragen und Kennzahlen',
        icon: Gauge,
      },
      {
        to: '/job-board',
        label: 'Auftragsverwaltung',
        shortLabel: 'Aufträge',
        description: 'Offene, geplante und überfällige Aufträge steuern',
        icon: Columns3,
      },
    )
  }
  list.push({
    to: '/changes',
    label: 'Änderungsanträge',
    shortLabel: 'Änderungen',
    description: 'Termin- und Honoraränderungen abstimmen',
    icon: ArrowLeftRight,
  })
  if (has('courses.manage')) {
    list.push({
      to: '/workbench',
      label: 'Aufgaben & Nachbereitung',
      shortLabel: 'Aufgaben',
      description: 'Zentrale Aufgaben, Eskalationen und Kursabschlüsse',
      icon: ListTodo,
    })
  }
  if (has('organisations.manage')) {
    list.push({
      to: '/enquiries',
      label: 'Kundenanfragen',
      shortLabel: 'Anfragen',
      description: 'Neue Schulungsanfragen sichten und zuweisen',
      icon: Inbox,
    })
  }
  if (has('users.manage')) {
    list.push({
      to: '/admin/accounts',
      label: 'Benutzerkonten',
      shortLabel: 'Konten',
      description: 'Rollen, Einladungen und Zugriffe pflegen',
      icon: UserCog,
    })
  }
  if (financeWorkspaceAccess(roles.value, perms).staff.overview) {
    list.push({
      to: '/admin/finance',
      label: 'Finanzverwaltung',
      shortLabel: 'Finanzen',
      description: 'Rechnungen, Auszahlungen und Berichte prüfen',
      icon: ChartColumn,
    })
  }
  if (has('support.manage')) {
    list.push({
      to: '/admin/platform/support',
      label: 'Support-Posteingang',
      shortLabel: 'Support',
      description: 'Support-Tickets bearbeiten und zuweisen',
      icon: LifeBuoy,
    })
  }
  if (platformAccess.some((p) => has(p))) {
    list.push({
      to: '/admin/platform',
      label: 'Plattform & E-Mail',
      shortLabel: 'Plattform',
      description: 'Zustellung, Branding und Systemstatus',
      icon: ServerCog,
    })
  }
  return list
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
const showParticipantOverview = computed(() => Boolean(roles.value.includes('participant')))
const agendaDefaultScope = computed<'personal' | 'courses'>(() =>
  scope.value?.company || (showParticipantOverview.value && !scope.value?.teaching && !scope.value?.staff)
    ? 'courses'
    : 'personal',
)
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
    <Card
      v-if="scope?.teaching"
      accent="mint"
      surface="tile"
      class="flex min-w-0 flex-wrap items-center justify-between gap-3 p-4"
    >
      <div class="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          shape="pill"
          :variant="todayAvailability?.kind === 'available' ? 'tinted' : 'outline'"
          :disabled="availabilityBusy || !online"
          @click="toggleTodayAvailability"
        >
          <CalendarCheck2 v-if="todayAvailability?.kind === 'available'" class="size-4" aria-hidden="true" />
          <CalendarX2 v-else class="size-4" aria-hidden="true" />
          {{
            todayAvailability?.kind === 'available'
              ? 'Heute verfügbar (ändern)'
              : 'Heute als verfügbar markieren'
          }}
        </Button>
        <Button v-if="pendingSubstitutions > 0" as-child size="sm" variant="outline" shape="pill">
          <NuxtLink to="/orders" class="flex items-center gap-1.5">
            <span>Offene Vertretungen</span>
            <Badge variant="warning" class="tabular-nums">{{ pendingSubstitutions }}</Badge>
          </NuxtLink>
        </Button>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button v-if="capabilities?.lms" as-child size="sm" shape="pill">
          <NuxtLink to="/lms">
            <GraduationCap class="size-4" aria-hidden="true" />
            Lernplattform öffnen
          </NuxtLink>
        </Button>
        <Button as-child size="sm" variant="ghost" shape="pill">
          <NuxtLink to="/calendar">Verfügbarkeit planen</NuxtLink>
        </Button>
      </div>
      <Alert v-if="availabilityError" tone="destructive" class="w-full">{{ availabilityError }}</Alert>
    </Card>
    <DashboardQuickActions
      v-if="scope && (scope.company || scope.teaching)"
      :company="scope.company"
      :teaching="scope.teaching"
      :manage="false"
      :lms="Boolean(capabilities?.lms)"
    />
    <section v-if="staffActions.length" aria-label="Verwaltung und Steuerung" class="min-w-0">
      <Card accent="lilac" class="grid min-w-0 gap-3.5 p-4 sm:gap-4 sm:p-5">
        <h3 class="font-display text-lg font-semibold tracking-tight">Steuerung &amp; Verwaltung</h3>
        <div class="grid min-w-0 grid-cols-2 gap-2.5 sm:gap-3 lg:grid-cols-3">
          <NuxtLink
            v-for="(item, index) in staffActions"
            :key="item.to"
            :to="item.to"
            :class="
              cn(
                'group flex min-w-0 items-center justify-between gap-2 rounded-2xl border border-hairline/90 border-t-[3px] border-t-tone bg-surface-muted/40 px-3 py-3 text-left shadow-2xs transition-all duration-150 hover:-translate-y-0.5 hover:border-tone/50 hover:bg-tone/10 hover:shadow-sm motion-reduce:hover:translate-y-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring max-lg:last:odd:col-span-2 sm:items-start sm:gap-3 sm:p-3.5',
                toneClass[toneAt(index)],
              )
            "
          >
            <span
              class="hidden size-9 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone transition-transform duration-150 group-hover:scale-105 sm:grid"
            >
              <component :is="item.icon" class="size-4" aria-hidden="true" />
            </span>
            <span class="grid min-w-0 flex-1 gap-0.5">
              <span class="flex min-w-0 items-center justify-between gap-1.5 sm:gap-2">
                <span class="min-w-0 text-xs leading-snug font-semibold wrap-break-word sm:text-sm">
                  <span v-if="item.shortLabel" aria-hidden="true" class="sm:hidden">{{
                    item.shortLabel
                  }}</span>
                  <span :class="item.shortLabel && 'max-sm:sr-only'">{{ item.label }}</span>
                </span>
                <ArrowRight
                  class="size-3.5 shrink-0 text-muted-foreground transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-tone sm:size-4"
                  aria-hidden="true"
                />
              </span>
              <span class="hidden text-xs text-muted-foreground wrap-anywhere sm:block">{{
                item.description
              }}</span>
            </span>
          </NuxtLink>
        </div>
      </Card>
    </section>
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
    <Card v-if="canReadFinancialSummary" accent="mint" surface="tile" class="p-4">
      <Disclosure
        v-model:open="showFinance"
        :label="scope?.company ? 'Finanzüberblick (Unternehmen)' : 'Finanzüberblick'"
      >
        <template #icon><Wallet aria-hidden="true" class="text-tone" /></template>
        <AsyncState
          v-if="financeState === 'loading' || financeState === 'denied' || financeState === 'unavailable'"
          :state="financeState"
          :variant="financeState === 'loading' ? 'grid' : undefined"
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
        <Card accent="blue" surface="tile" class="min-w-0 p-4">
          <Agenda v-if="scope" compact :default-scope="agendaDefaultScope" />
          <Skeleton v-else class="h-48 w-full rounded-xl" />
        </Card>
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
