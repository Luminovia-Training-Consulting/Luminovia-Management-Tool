import { onScopeDispose, ref, shallowRef, watch, type ComputedRef, type Ref } from 'vue'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { coursePage, courseRequest } from '~/lib/course-library'
import { sessionReadRequest } from '~/lib/order-request'
import { readProfile } from '~/lib/profile'
import { peekPortalQuery, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import { accessDenied, type ScopedRpc } from '~/lib/scoped-rpc'
import {
  DASHBOARD_SWR_TTL_MS,
  readFinancialSummary,
  upcomingOverviewCourses,
  type DashboardFinancialSummaryRow,
  type OverviewCourseItem,
} from '~/lib/dashboard'

export interface OverviewFeedsOptions {
  client: SupabaseClient | null
  session: Readonly<Ref<Session | null>>
  request: Readonly<Ref<ScopedRpc | undefined>>
  actor: ComputedRef<string>
  metaDisplayName: ComputedRef<string>
  canReadFinancialSummary: ComputedRef<boolean>
  canReadUpcomingCourses: ComputedRef<boolean>
}

export function useOverviewFeeds(options: OverviewFeedsOptions) {
  const {
    client,
    session,
    request,
    actor,
    metaDisplayName,
    canReadFinancialSummary,
    canReadUpcomingCourses,
  } = options

  const profileName = ref('')
  const showFinance = ref(false)
  const financeRows = shallowRef<DashboardFinancialSummaryRow[]>()
  const financeState = ref<'idle' | 'loading' | 'unavailable' | 'denied'>('idle')
  const upcomingCourses = shallowRef<OverviewCourseItem[]>([])
  const upcomingCoursesState = ref<'idle' | 'loading' | 'unavailable' | 'denied'>('idle')
  const upcomingCoursesReload = ref(0)

  let upcomingCoursesController: AbortController | undefined
  onScopeDispose(() => {
    upcomingCoursesController?.abort()
  })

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

  function resetFeeds() {
    showFinance.value = false
    financeRows.value = undefined
    financeState.value = 'idle'
    upcomingCourses.value = []
    upcomingCoursesState.value = 'idle'
  }

  return {
    profileName,
    showFinance,
    financeRows,
    financeState,
    upcomingCourses,
    upcomingCoursesState,
    loadFinancialOverview,
    reloadUpcomingCourses,
    resetFeeds,
  }
}
