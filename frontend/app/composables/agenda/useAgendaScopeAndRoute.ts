import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { calendarDate, dayKey, localDay } from '~/lib/agenda'
import { monthsForDayRange, type AgendaScope } from '~/lib/agenda-cache'
import { monthDays } from '~/lib/agenda-display'
import { hasAdminAccess } from '~/lib/navigation'
import { readStorage, writeStorage } from '~/lib/storage'

const CALENDAR_SCOPE_KEY_PREFIX = 'luminovia:calendar-scope:'

export function useAgendaScopeAndRoute(opts: {
  compact: () => boolean
  defaultScope: () => AgendaScope | undefined
  today: string
}) {
  const client = usePortal()
  const { session, authenticated, permissions } = usePortalAuth()
  const route = useRoute()
  const router = useRouter()

  const day = computed(() =>
    !opts.compact() && calendarDate(route.query.day) ? String(route.query.day) : opts.today,
  )
  const first = computed(() => calendarDate(day.value)!)
  const actorId = computed(() => (authenticated.value ? (session.value?.user.id ?? '') : ''))
  const permKey = computed(() => permissions.value.join(','))
  const { roles: sessionRoles, loaded: rolesLoaded } = useSessionRoles(
    () => !opts.compact() || !hasAdminAccess(permissions.value),
  )
  const isAdminOrOwner = computed(() => sessionRoles.value.some((r) => r === 'admin' || r === 'owner'))
  const isStaffOrAdmin = computed(
    () =>
      isAdminOrOwner.value || sessionRoles.value.includes('management') || hasAdminAccess(permissions.value),
  )
  const isTeaching = computed(() =>
    sessionRoles.value.some((r) => r === 'lecturer' || r === 'senior_lecturer'),
  )
  const isClient = computed(() => sessionRoles.value.includes('client'))
  const isParticipant = computed(() => sessionRoles.value.includes('participant'))
  const isGuestOnly = computed(
    () =>
      rolesLoaded.value &&
      !isStaffOrAdmin.value &&
      !isTeaching.value &&
      !isClient.value &&
      !isParticipant.value &&
      sessionRoles.value.includes('guest'),
  )
  const isParticipantOnly = computed(
    () =>
      rolesLoaded.value &&
      !isStaffOrAdmin.value &&
      !isTeaching.value &&
      !isClient.value &&
      isParticipant.value,
  )
  // Pure participant and client accounts cannot call personal_calendar_window; lock them to courses.
  const coursesOnlyRole = computed(
    () =>
      rolesLoaded.value &&
      !isStaffOrAdmin.value &&
      !isTeaching.value &&
      (isParticipant.value || isClient.value),
  )
  const canSwitchScope = computed(() => !isGuestOnly.value && !coursesOnlyRole.value)
  const canReadCalendar = computed(() =>
    Boolean(actorId.value && client && (isStaffOrAdmin.value || rolesLoaded.value) && !isGuestOnly.value),
  )

  const monthly = computed(() => !opts.compact() && route.query.view !== 'week')
  const month = computed(() => (monthly.value ? day.value.slice(0, 7) : ''))
  const days = computed(() => (month.value ? monthDays(month.value) : []))
  const weekDays = computed(() =>
    opts.compact() ? [] : Array.from({ length: 7 }, (_, i) => dayKey(localDay(first.value, i))),
  )
  const activeEndDay = computed(() => dayKey(localDay(first.value, 6)))
  const visibleMonths = computed(() =>
    monthly.value ? [month.value] : monthsForDayRange(day.value, activeEndDay.value),
  )

  const storedScope = ref<AgendaScope | undefined>(undefined)
  watch(
    actorId,
    (uid) => {
      if (opts.compact() || !uid) {
        storedScope.value = undefined
        return
      }
      const raw = readStorage(`${CALENDAR_SCOPE_KEY_PREFIX}${uid}`, 'session')
      storedScope.value = raw === 'personal' || raw === 'courses' ? raw : undefined
    },
    { immediate: true, flush: 'sync' },
  )
  const compactScope = ref<AgendaScope>(opts.defaultScope() ?? 'courses')
  const compactScopeTouched = ref(false)
  watch(
    () => [opts.defaultScope(), actorId.value] as const,
    ([nextDefault], prev) => {
      if (prev && actorId.value !== prev[1]) compactScopeTouched.value = false
      if (!compactScopeTouched.value) compactScope.value = nextDefault ?? 'courses'
    },
    { flush: 'sync' },
  )
  function setCompactScope(courses: boolean) {
    if (coursesOnlyRole.value || isGuestOnly.value) return
    compactScopeTouched.value = true
    compactScope.value = courses ? 'courses' : 'personal'
  }

  function toggleView() {
    void router.replace({
      query: { ...route.query, day: day.value, view: monthly.value ? 'week' : undefined },
    })
  }

  const shared = computed(() => {
    if (opts.compact()) return coursesOnlyRole.value ? true : compactScope.value === 'courses'
    if (coursesOnlyRole.value) return true
    if (route.query.scope === 'courses') return true
    if (route.query.scope === 'personal') return !rolesLoaded.value && !isStaffOrAdmin.value
    if (storedScope.value) {
      if (storedScope.value === 'personal' && !rolesLoaded.value && !isStaffOrAdmin.value) return true
      return storedScope.value === 'courses'
    }
    const def = opts.defaultScope()
    if (def) {
      if (def === 'personal' && !rolesLoaded.value && !isStaffOrAdmin.value) return true
      return def === 'courses'
    }
    return !rolesLoaded.value && !isStaffOrAdmin.value
  })
  const scope = computed<AgendaScope>(() => (shared.value ? 'courses' : 'personal'))
  const run = computed(() => (shared.value ? z.uuid().safeParse(route.query.run).data : undefined))
  const pendingDay = ref('')
  watch(
    () => route.query.day,
    () => {
      pendingDay.value = ''
    },
  )
  const activeDay = computed(() =>
    !opts.compact() && calendarDate(pendingDay.value) ? pendingDay.value : day.value,
  )
  const activeDate = computed(() => calendarDate(activeDay.value) ?? first.value)

  function persistScope(courses: boolean) {
    if (opts.compact() || !actorId.value || coursesOnlyRole.value) return
    const nextScope: AgendaScope = courses ? 'courses' : 'personal'
    storedScope.value = nextScope
    writeStorage(`${CALENDAR_SCOPE_KEY_PREFIX}${actorId.value}`, nextScope, 'session')
  }
  function navigate(value: string, courses = shared.value, focus = run.value) {
    if (!calendarDate(value) || opts.compact()) return
    const nextCourses = coursesOnlyRole.value ? true : courses
    pendingDay.value = value
    const scopeParam: AgendaScope = nextCourses ? 'courses' : 'personal'
    void router.replace({
      query: { ...route.query, day: value, scope: scopeParam, run: focus || undefined },
    })
  }
  function selectScope(courses: boolean) {
    if (coursesOnlyRole.value || isGuestOnly.value) return
    persistScope(courses)
    navigate(day.value, courses, '')
  }

  return {
    day,
    first,
    actorId,
    permKey,
    sessionRoles,
    rolesLoaded,
    isStaffOrAdmin,
    isTeaching,
    isGuestOnly,
    isParticipantOnly,
    coursesOnlyRole,
    canSwitchScope,
    canReadCalendar,
    monthly,
    days,
    weekDays,
    visibleMonths,
    shared,
    scope,
    run,
    activeDay,
    activeDate,
    setCompactScope,
    toggleView,
    navigate,
    selectScope,
  }
}
