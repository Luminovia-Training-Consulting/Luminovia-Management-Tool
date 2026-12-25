<script setup lang="ts">
import { computed, defineAsyncComponent, h, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRouter, useState } from '#app'
import { USkeleton } from '#components'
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
import { coursePage, courseRequest } from '~/lib/course-library'
import { financeWorkspaceAccess } from '~/lib/finance-routes'
import { formatCurrencyDe, getDateTimeFormatter } from '~/lib/format-cache'
import { loadJobSubstitutions } from '~/lib/job-substitutions'
import { hasAdminAccess } from '~/lib/navigation'
import { sessionReadRequest } from '~/lib/order-request'
import { hasProfileDocuments, readProfile } from '~/lib/profile'
import { peekPortalQuery, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import { accessDenied } from '~/lib/scoped-rpc'
import { portalCardClass, toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
import {
  DASHBOARD_LAYOUT_TTL_MS,
  DASHBOARD_SWR_TTL_MS,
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
  upcomingOverviewCourses,
  type DashboardFinancialSummaryRow,
  type OverviewCourseItem,
} from '~/lib/dashboard'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AssignmentPreview from '~/components/organisms/AssignmentPreview.vue'
import DashboardQuickActions from '~/components/molecules/DashboardQuickActions.vue'
import OverviewSearch from '~/components/molecules/OverviewSearch.vue'
import OverviewMetrics from '~/components/molecules/OverviewMetrics.vue'
import OverviewUpcomingCoursesCard from '~/components/organisms/OverviewUpcomingCoursesCard.vue'
import DashboardFollowups from '~/components/molecules/DashboardFollowups.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'

type StaffAction = {
  to: string
  label: string
  shortLabel?: string
  description: string
  icon: string
}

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
const showFinance = ref(false)
const financeRows = shallowRef<DashboardFinancialSummaryRow[]>()
const financeState = ref<'idle' | 'loading' | 'unavailable' | 'denied'>('idle')
const pendingSubstitutions = ref(0)
const todayAvailableEntries = shallowRef<AvailabilityEntry[]>([])
const todayAvailable = computed(() => todayAvailableEntries.value[0] ?? null)
const todayUnavailable = shallowRef<AvailabilityEntry | null>(null)
const availabilityBusy = ref(false)
const availabilityError = ref('')
const upcomingCourses = shallowRef<OverviewCourseItem[]>([])
const upcomingCoursesState = ref<'idle' | 'loading' | 'unavailable' | 'denied'>('idle')
const upcomingCoursesReload = ref(0)
let lecturerWidgetController: AbortController | undefined
let toggleAbortController: AbortController | undefined
let upcomingCoursesController: AbortController | undefined
onScopeDispose(() => {
  lecturerWidgetController?.abort()
  toggleAbortController?.abort()
  upcomingCoursesController?.abort()
})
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
    (scope.value?.staff ||
      scope.value?.company ||
      permissions.value.includes('finance.gross.read') ||
      permissions.value.includes('finance.manage')),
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
  todayAvailableEntries.value = []
  todayUnavailable.value = null
  availabilityError.value = ''
  upcomingCourses.value = []
  upcomingCoursesState.value = 'idle'
})

const isGuestOnly = computed(
  () =>
    rolesLoaded.value &&
    !hasAdminAccess(permissions.value) &&
    roles.value.includes('guest') &&
    !roles.value.some(
      (r) =>
        r === 'admin' ||
        r === 'owner' ||
        r === 'management' ||
        r === 'client' ||
        r === 'lecturer' ||
        r === 'senior_lecturer' ||
        r === 'participant',
    ),
)
const canReadUpcomingCourses = computed(() =>
  Boolean(
    actor.value &&
    client &&
    session.value &&
    online.value &&
    (permissions.value.includes('courses.manage') ||
      permissions.value.includes('jobs.manage') ||
      scope.value?.staff ||
      scope.value?.company ||
      scope.value?.teaching),
  ),
)
function reloadUpcomingCourses() {
  upcomingCoursesReload.value++
}
watch(
  [actor, canReadUpcomingCourses, upcomingCoursesReload],
  ([uid, allowed], _, cleanup) => {
    upcomingCoursesController?.abort()
    if (!uid || !allowed || !client || !session.value) {
      if (!allowed) upcomingCourses.value = []
      upcomingCoursesState.value = 'idle'
      return
    }
    const controller = new AbortController()
    upcomingCoursesController = controller
    cleanup(() => controller.abort())
    const currentSession = session.value
    const cacheKey = portalDomainKey(uid, 'dashboard:upcoming_courses')
    const cached = peekPortalQuery<OverviewCourseItem[]>(cacheKey)
    if (cached) {
      upcomingCourses.value = cached
      upcomingCoursesState.value = 'idle'
    } else {
      upcomingCoursesState.value = 'loading'
    }
    void swrPortalQuery(
      cacheKey,
      DASHBOARD_SWR_TTL_MS,
      async (signal) => {
        const raw = await sessionReadRequest(
          client,
          currentSession,
          'course_library',
          courseRequest(uid),
          signal,
        )
        return upcomingOverviewCourses(coursePage(raw))
      },
      (fresh) => {
        if (!controller.signal.aborted && actor.value === uid) {
          upcomingCourses.value = fresh
          upcomingCoursesState.value = 'idle'
        }
      },
      controller.signal,
    )
      .then((rows) => {
        if (!controller.signal.aborted && actor.value === uid) {
          upcomingCourses.value = rows
          upcomingCoursesState.value = 'idle'
        }
      })
      .catch((err) => {
        if (!controller.signal.aborted && actor.value === uid) {
          if (accessDenied(err)) {
            upcomingCourses.value = []
            upcomingCoursesState.value = 'denied'
          } else {
            upcomingCoursesState.value = 'unavailable'
          }
        }
      })
  },
  { immediate: true },
)

function todayBounds() {
  const now = new Date()
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0, 0, 0)
  const end = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 0, 0, 0, 0)
  return {
    fromMs: start.getTime(),
    toMs: end.getTime(),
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
    todayAvailableEntries.value = []
    todayUnavailable.value = null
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
      todayAvailableEntries.value = availResult.value.filter((entry) => entry.kind === 'available')
      todayUnavailable.value = availResult.value.find((entry) => entry.kind === 'unavailable') ?? null
    }
  },
  { immediate: true },
)

async function refreshTodayAvailability(
  ctx: {
    client: NonNullable<typeof client>
    session: NonNullable<typeof session.value>
    signal: AbortSignal
  },
  fromIso: string,
  toIso: string,
) {
  const refreshed = await readMyAvailability(ctx, fromIso, toIso, true)
  if (!ctx.signal.aborted) {
    todayAvailableEntries.value = refreshed.filter((entry) => entry.kind === 'available')
    todayUnavailable.value = refreshed.find((entry) => entry.kind === 'unavailable') ?? null
  }
}

async function clearTodayFromEntry(
  ctx: {
    client: NonNullable<typeof client>
    session: NonNullable<typeof session.value>
    signal: AbortSignal
  },
  entry: AvailabilityEntry,
  fromMs: number,
  toMs: number,
  fromIso: string,
  toIso: string,
) {
  const entryStart = Date.parse(entry.starts_at)
  const entryEnd = Date.parse(entry.ends_at)
  if (entryEnd <= fromMs || entryStart >= toMs) return
  if (entryStart >= fromMs && entryEnd <= toMs) {
    await removeAvailability(ctx, entry.id, entry.version)
    return
  }
  if (entryStart < fromMs && entryEnd > toMs) {
    // Create the trailing segment first so the original block stays intact if creation fails.
    const tailId = await saveAvailability(ctx, {
      kind: entry.kind,
      starts_at: toIso,
      ends_at: entry.ends_at,
      time_zone: entry.time_zone,
      notes: entry.notes,
      share_with_management: entry.share_with_management,
    })
    try {
      await saveAvailability(ctx, {
        id: entry.id,
        version: entry.version,
        kind: entry.kind,
        starts_at: entry.starts_at,
        ends_at: fromIso,
        time_zone: entry.time_zone,
        notes: entry.notes,
        share_with_management: entry.share_with_management,
      })
    } catch (trimError) {
      await removeAvailability(ctx, tailId, 1).catch(() => undefined)
      throw trimError
    }
    return
  }
  if (entryStart < fromMs) {
    await saveAvailability(ctx, {
      id: entry.id,
      version: entry.version,
      kind: entry.kind,
      starts_at: entry.starts_at,
      ends_at: fromIso,
      time_zone: entry.time_zone,
      notes: entry.notes,
      share_with_management: entry.share_with_management,
    })
    return
  }
  await saveAvailability(ctx, {
    id: entry.id,
    version: entry.version,
    kind: entry.kind,
    starts_at: toIso,
    ends_at: entry.ends_at,
    time_zone: entry.time_zone,
    notes: entry.notes,
    share_with_management: entry.share_with_management,
  })
}

async function toggleTodayAvailability() {
  const currentSession = session.value
  if (!client || !currentSession || availabilityBusy.value) return
  const { fromMs, toMs, fromIso, toIso, zone } = todayBounds()
  const existingEntries = todayAvailableEntries.value
  if (!existingEntries.length && todayUnavailable.value) {
    availabilityError.value = 'Für heute besteht eine Abwesenheit – bitte im Kalender anpassen.'
    return
  }
  const hasInvalidBounds = existingEntries.some((entry) => {
    const startMs = Date.parse(entry.starts_at)
    const endMs = Date.parse(entry.ends_at)
    return !Number.isFinite(startMs) || !Number.isFinite(endMs) || startMs >= endMs
  })
  if (hasInvalidBounds) {
    availabilityError.value = 'Verfügbarkeit konnte nicht aktualisiert werden.'
    return
  }
  toggleAbortController?.abort()
  const controller = new AbortController()
  toggleAbortController = controller
  availabilityBusy.value = true
  availabilityError.value = ''
  const ctx = { client, session: currentSession, signal: controller.signal }
  try {
    if (existingEntries.length) {
      for (const entry of existingEntries) {
        await clearTodayFromEntry(ctx, entry, fromMs, toMs, fromIso, toIso)
      }
    } else {
      await saveAvailability(ctx, {
        kind: 'available',
        starts_at: fromIso,
        ends_at: toIso,
        time_zone: zone,
        notes: 'Über Übersicht als verfügbar markiert',
        share_with_management: true,
      })
    }
    await refreshTodayAvailability(ctx, fromIso, toIso)
  } catch {
    if (!controller.signal.aborted) {
      availabilityError.value = 'Verfügbarkeit konnte nicht aktualisiert werden.'
      await refreshTodayAvailability(ctx, fromIso, toIso).catch(() => undefined)
    }
  } finally {
    if (toggleAbortController === controller) {
      toggleAbortController = undefined
      availabilityBusy.value = false
    }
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
  const perms = permissions.value
  const has = (p: string) => perms.includes(p)
  const canManageStaff = Boolean(scope.value?.manage)
  const canSeeCourses = Boolean(scope.value?.staff || canManageStaff || has('courses.manage'))
  if (!canManageStaff && !canSeeCourses) return []
  const list: StaffAction[] = []
  if (canManageStaff && hasAdminAccess(perms)) {
    list.push({
      to: '/admin',
      label: 'Verwaltungsübersicht',
      shortLabel: 'Verwaltung',
      description: 'Zentrale Steuerung für Betrieb und Verzeichnis',
      icon: 'i-lucide-sliders-horizontal',
    })
  }
  if (canSeeCourses) {
    list.push({
      to: '/courses',
      label: 'Kurse & Planung',
      shortLabel: 'Kurse',
      description: 'Aktive, geplante und archivierte Kurse verwalten',
      icon: 'i-lucide-book-open',
    })
  }
  if (!canManageStaff) return list
  if (has('jobs.manage')) {
    list.push(
      {
        to: '/control-center',
        label: 'Leitstand',
        description: 'Tagesbetrieb, offene Anfragen und Kennzahlen',
        icon: 'i-lucide-gauge',
      },
      {
        to: '/job-board',
        label: 'Auftragsverwaltung',
        shortLabel: 'Aufträge',
        description: 'Offene, geplante und überfällige Aufträge steuern',
        icon: 'i-lucide-columns-3',
      },
    )
  }
  list.push({
    to: '/changes',
    label: 'Änderungsanträge',
    shortLabel: 'Änderungen',
    description: 'Termin- und Honoraränderungen abstimmen',
    icon: 'i-lucide-arrow-left-right',
  })
  if (has('courses.manage')) {
    list.push({
      to: '/workbench',
      label: 'Aufgaben & Nachbereitung',
      shortLabel: 'Aufgaben',
      description: 'Zentrale Aufgaben, Eskalationen und Kursabschlüsse',
      icon: 'i-lucide-list-todo',
    })
  }
  if (has('organisations.manage')) {
    list.push({
      to: '/enquiries',
      label: 'Kundenanfragen',
      shortLabel: 'Anfragen',
      description: 'Neue Schulungsanfragen sichten und zuweisen',
      icon: 'i-lucide-inbox',
    })
  }
  if (has('users.manage')) {
    list.push({
      to: '/admin/accounts',
      label: 'Benutzerkonten',
      shortLabel: 'Konten',
      description: 'Rollen, Einladungen und Zugriffe pflegen',
      icon: 'i-lucide-user-cog',
    })
  }
  if (financeWorkspaceAccess(roles.value, perms).staff.overview) {
    list.push({
      to: '/admin/finance',
      label: 'Finanzverwaltung',
      shortLabel: 'Finanzen',
      description: 'Rechnungen, Auszahlungen und Berichte prüfen',
      icon: 'i-lucide-chart-column',
    })
  }
  if (has('support.manage')) {
    list.push({
      to: '/admin/platform/support',
      label: 'Support-Posteingang',
      shortLabel: 'Support',
      description: 'Support-Tickets bearbeiten und zuweisen',
      icon: 'i-lucide-life-buoy',
    })
  }
  if (platformAccess.some((p) => has(p))) {
    list.push({
      to: '/admin/platform',
      label: 'Plattform & E-Mail',
      shortLabel: 'Plattform',
      description: 'Zustellung, Branding und Systemstatus',
      icon: 'i-lucide-server-cog',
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
    <PageHeader
      accent="blue"
      :level="2"
      :eyebrow="day"
      :title="greeting"
      description="Kurse, Aufträge und Zusammenarbeit – dein Überblick für heute."
    >
      <template #actions>
        <UButton
          v-if="unreadCount > 0"
          to="/notifications"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-bell"
          class="rounded-full"
        >
          <span class="tabular-nums">{{ unreadCount }}</span> ungelesen
        </UButton>
        <UButton
          to="/settings"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-sliders-horizontal"
          class="rounded-full"
        >
          Ansicht anpassen
        </UButton>
      </template>
    </PageHeader>
    <OverviewSearch v-if="portalSearch" @submit="search" />
    <div v-if="!online" role="status" class="rounded-2xl border bg-default p-4 text-sm">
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
      <USkeleton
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
    <UCard
      v-if="scope?.teaching"
      :class="portalCardClass({ accent: 'mint', surface: 'tile' })"
      :ui="{ body: 'flex min-w-0 flex-wrap items-center justify-between gap-3 p-4' }"
    >
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          type="button"
          size="sm"
          :color="todayAvailable ? 'primary' : 'neutral'"
          :variant="todayAvailable ? 'soft' : 'outline'"
          :icon="todayAvailable ? 'i-lucide-calendar-check-2' : 'i-lucide-calendar-x-2'"
          :disabled="availabilityBusy || !online"
          class="rounded-full"
          @click="toggleTodayAvailability"
        >
          {{
            todayAvailable
              ? 'Heute verfügbar (ändern)'
              : todayUnavailable
                ? 'Heute abwesend (Kalender)'
                : 'Heute als verfügbar markieren'
          }}
        </UButton>
        <UButton
          v-if="pendingSubstitutions > 0"
          to="/orders"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
        >
          <span>Offene Vertretungen</span>
          <UBadge color="warning" variant="soft" class="tabular-nums">{{ pendingSubstitutions }}</UBadge>
        </UButton>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="capabilities?.lms"
          to="/lms"
          size="sm"
          color="primary"
          variant="solid"
          icon="i-lucide-graduation-cap"
          class="rounded-full"
        >
          Lernplattform öffnen
        </UButton>
        <UButton to="/calendar" size="sm" color="neutral" variant="ghost" class="rounded-full">
          Verfügbarkeit planen
        </UButton>
      </div>
      <UAlert
        v-if="availabilityError"
        color="error"
        variant="soft"
        role="alert"
        :description="availabilityError"
        class="w-full"
      />
    </UCard>
    <DashboardQuickActions
      v-if="scope && (scope.company || scope.teaching)"
      :company="scope.company"
      :teaching="scope.teaching"
      :manage="false"
      :lms="Boolean(capabilities?.lms)"
      :permissions="permissions"
    />
    <section v-if="staffActions.length" aria-label="Verwaltung und Steuerung" class="min-w-0">
      <UCard
        :class="portalCardClass({ accent: 'lilac' })"
        :ui="{ body: 'grid min-w-0 gap-3.5 p-4 sm:gap-4 sm:p-5' }"
      >
        <h3 class="font-display text-lg font-semibold tracking-tight">Steuerung &amp; Verwaltung</h3>
        <div class="grid min-w-0 grid-cols-2 gap-2.5 sm:gap-3 lg:grid-cols-3">
          <NuxtLink
            v-for="(item, index) in staffActions"
            :key="item.to"
            :to="item.to"
            :class="
              cn(
                'group flex min-w-0 items-center justify-between gap-2 rounded-2xl border border-hairline/90 border-t-[3px] border-t-tone bg-surface-muted/40 px-3 py-3 text-left shadow-2xs transition-all duration-150 hover:-translate-y-0.5 hover:border-tone/50 hover:bg-tone/10 hover:shadow-sm motion-reduce:hover:translate-y-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary max-lg:last:odd:col-span-2 sm:items-start sm:gap-3 sm:p-3.5',
                toneClass[toneAt(index)],
              )
            "
          >
            <span
              class="hidden size-9 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone transition-transform duration-150 group-hover:scale-105 sm:grid"
            >
              <UIcon :name="item.icon" class="size-4" aria-hidden="true" />
            </span>
            <span class="grid min-w-0 flex-1 gap-0.5">
              <span class="flex min-w-0 items-center justify-between gap-1.5 sm:gap-2">
                <span class="min-w-0 text-xs leading-snug font-semibold wrap-break-word sm:text-sm">
                  <span v-if="item.shortLabel" aria-hidden="true" class="sm:hidden">{{
                    item.shortLabel
                  }}</span>
                  <span :class="item.shortLabel && 'max-sm:sr-only'">{{ item.label }}</span>
                </span>
                <UIcon
                  name="i-lucide-arrow-right"
                  class="size-3.5 shrink-0 text-muted transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-tone sm:size-4"
                  aria-hidden="true"
                />
              </span>
              <span class="hidden text-xs text-muted wrap-anywhere sm:block">{{ item.description }}</span>
            </span>
          </NuxtLink>
        </div>
      </UCard>
    </section>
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
    <UCard
      v-if="canReadFinancialSummary"
      :class="portalCardClass({ accent: 'mint', surface: 'tile' })"
      :ui="{ body: 'p-4' }"
    >
      <PortalDisclosure
        v-model:open="showFinance"
        :label="scope?.company ? 'Finanzüberblick (Unternehmen)' : 'Finanzüberblick'"
      >
        <template #icon
          ><UIcon name="i-lucide-wallet" aria-hidden="true" class="size-4 shrink-0 text-tone"
        /></template>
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
            <dt class="truncate text-xs text-muted">
              {{ row.organisation_name || financeKindLabels[row.kind] }} · {{ row.currency }}
            </dt>
            <dd class="font-display text-lg font-semibold tabular-nums">
              {{ formatCurrencyDe(row.amount, row.currency) }}
            </dd>
            <dd v-if="row.accepted_gross !== null" class="text-xs text-muted tabular-nums">
              Akzeptiert brutto: {{ formatCurrencyDe(row.accepted_gross, row.currency) }}
            </dd>
          </div>
        </dl>
      </PortalDisclosure>
    </UCard>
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
          :courses="upcomingCourses"
          :state="upcomingCoursesState"
          @retry="reloadUpcomingCourses"
        />
        <UCard
          v-if="(hasAdminAccess(permissions) || rolesLoaded) && !isGuestOnly"
          :class="cn(portalCardClass({ accent: 'blue', surface: 'tile' }), 'min-w-0')"
          :ui="{ body: 'min-w-0 p-4' }"
        >
          <Agenda compact default-scope="courses" />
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
