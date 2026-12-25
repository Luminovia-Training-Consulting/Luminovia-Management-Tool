import { computed, onUnmounted, watch, type ComputedRef, type Ref } from 'vue'
import { queryOptions, useQueries, type QueryKey } from '@tanstack/vue-query'
import {
  assignmentRows,
  courseRows,
  createCalendarBundleLoader,
  dayKey,
  eventRows,
  localDay,
  windowRows,
  type Appointment,
} from '~/lib/agenda'
import {
  AGENDA_FRESH_TTL_MS,
  AGENDA_STALE_WINDOW_MS,
  adjacentMonths,
  agendaBucketQueryKey,
  agendaSourceNames,
  monthsForDayRange,
  monthWindowBounds,
  removeAgendaBucket,
  sliceAppointmentsToRange,
  type AgendaScope,
  type AgendaSourceName,
} from '~/lib/agenda-cache'
import { shiftIsoDayByMonths } from '~/lib/agenda-ics'
import { aggregateAgendaViewState } from '~/lib/agenda-view-state'
import { portalQueryClient } from '~/lib/query-client'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'

type BucketTask = {
  actor: string
  month: string
  source: AgendaSourceName
  bounds: { start: Date; end: Date }
  queryKey: readonly ['portal', string, string, ...unknown[]]
}

export interface AgendaBucketsOptions {
  compact: () => boolean
  actorId: ComputedRef<string>
  permKey: ComputedRef<string>
  scope: ComputedRef<AgendaScope>
  shared: ComputedRef<boolean>
  zone: Ref<string>
  day: ComputedRef<string>
  first: ComputedRef<Date>
  monthly: ComputedRef<boolean>
  visibleMonths: ComputedRef<string[]>
  range: ComputedRef<{ start: Date; end: Date }>
  canReadCalendar: ComputedRef<boolean>
  canSwitchScope: ComputedRef<boolean>
  rolesLoaded: ComputedRef<boolean>
  isStaffOrAdmin: ComputedRef<boolean>
  isTeaching: ComputedRef<boolean>
}

export function useAgendaBuckets(opts: AgendaBucketsOptions) {
  const client = usePortal()
  const { session, authenticated } = usePortalAuth()

  let bundleLoader:
    | { client: NonNullable<typeof client>; loader: ReturnType<typeof createCalendarBundleLoader> }
    | undefined

  function getBundleLoader() {
    if (!client) return undefined
    if (!bundleLoader || bundleLoader.client !== client) {
      bundleLoader = { client, loader: createCalendarBundleLoader(client) }
    }
    return bundleLoader.loader
  }

  function sourceLoader(
    actor: string,
    source: AgendaSourceName,
    from: Date,
    to: Date,
  ): (sharedSignal: AbortSignal) => Promise<Appointment[]> {
    if (!client) return () => Promise.reject(new Error('denied'))
    switch (source) {
      case 'courses':
        return (s) => {
          const firstPage = getBundleLoader()?.loadFirstPage(from, to, s)
          return courseRows(client, from, to, s, firstPage ? { includeEvents: true, firstPage } : undefined)
        }
      case 'events':
        return (s) => {
          const bundledFirstPage = getBundleLoader()?.getInflight(from, to, s)
          return eventRows(client, from, to, s, bundledFirstPage ? { bundledFirstPage } : undefined)
        }
      case 'personal':
        return (s) => windowRows(client, actor, 'personal', from, to, s)
      case 'assignments':
        return (s) => assignmentRows(client, actor, from, to, s)
    }
  }

  const bucketTasks = computed<BucketTask[]>(() => {
    const actor = opts.actorId.value
    if (!actor || !client) return []
    const currentScope = opts.scope.value
    const currentZone = opts.zone.value
    const currentPermKey = opts.permKey.value
    const sources = agendaSourceNames(currentScope)
    const tasks: BucketTask[] = []
    for (const targetMonth of opts.visibleMonths.value) {
      let bounds: { start: Date; end: Date }
      try {
        bounds = monthWindowBounds(targetMonth, currentZone)
      } catch {
        continue
      }
      for (const source of sources) {
        tasks.push({
          actor,
          month: targetMonth,
          source,
          bounds,
          queryKey: agendaBucketQueryKey(
            actor,
            currentPermKey,
            currentScope,
            targetMonth,
            source,
            currentZone,
          ),
        })
      }
    }
    return tasks
  })

  const sourceQueries = useQueries(
    {
      queries: () =>
        bucketTasks.value.map((task) =>
          queryOptions({
            queryKey: task.queryKey,
            enabled: opts.canReadCalendar.value,
            staleTime: AGENDA_FRESH_TTL_MS,
            gcTime: AGENDA_FRESH_TTL_MS + AGENDA_STALE_WINDOW_MS,
            retry: false,
            queryFn: async ({ signal }): Promise<Appointment[]> => {
              if (!client) throw new Error('denied')
              const rows = await sourceLoader(
                task.actor,
                task.source,
                task.bounds.start,
                task.bounds.end,
              )(signal)
              return sliceAppointmentsToRange(rows, task.bounds.start, task.bounds.end)
            },
          }),
        ),
    },
    portalQueryClient,
  )

  const agendaViewState = computed(() =>
    aggregateAgendaViewState({
      hasActorAndClient: Boolean(opts.actorId.value && client),
      tasks: bucketTasks.value,
      results: sourceQueries.value,
      range: opts.range.value,
      shared: opts.shared.value,
    }),
  )

  function refetchActive() {
    if (!opts.actorId.value || !client) return
    for (const task of bucketTasks.value) {
      void portalQueryClient.invalidateQueries({
        queryKey: task.queryKey,
        exact: true,
        refetchType: 'active',
      })
    }
  }

  let cancelIdlePrefetch: (() => void) | undefined
  function clearIdlePrefetch() {
    cancelIdlePrefetch?.()
    cancelIdlePrefetch = undefined
  }
  let lastDeniedKeys: QueryKey[] = []
  function cleanupStaleDeniedKeys(activeKeys?: Set<string>) {
    const remaining: QueryKey[] = []
    for (const key of lastDeniedKeys) {
      if (activeKeys?.has(JSON.stringify(key))) remaining.push(key)
      else removeAgendaBucket(key)
    }
    lastDeniedKeys = remaining
  }

  function prefetchMonths(
    actor: string,
    targetScope: AgendaScope,
    currentZone: string,
    months: readonly string[],
  ) {
    if (!client || !opts.canReadCalendar.value) return
    const currentPermKey = opts.permKey.value
    const sources = agendaSourceNames(targetScope)
    for (const targetMonth of months) {
      let bounds: { start: Date; end: Date }
      try {
        bounds = monthWindowBounds(targetMonth, currentZone)
      } catch {
        continue
      }
      for (const source of sources) {
        const queryKey = agendaBucketQueryKey(
          actor,
          currentPermKey,
          targetScope,
          targetMonth,
          source,
          currentZone,
        )
        void portalQueryClient
          .prefetchQuery({
            queryKey,
            staleTime: AGENDA_FRESH_TTL_MS,
            gcTime: AGENDA_FRESH_TTL_MS + AGENDA_STALE_WINDOW_MS,
            retry: false,
            queryFn: async ({ signal }): Promise<Appointment[]> => {
              const rows = await sourceLoader(actor, source, bounds.start, bounds.end)(signal)
              return sliceAppointmentsToRange(rows, bounds.start, bounds.end)
            },
          })
          .catch(() => {
            // Intent and idle prefetches fail silently and never interrupt the active view.
          })
      }
    }
  }

  function scheduleAdjacentPrefetch(
    actor: string,
    targetScope: AgendaScope,
    currentZone: string,
    months: readonly string[],
  ) {
    if (opts.compact() || !opts.canReadCalendar.value || typeof window === 'undefined' || !months.length) {
      return
    }
    clearIdlePrefetch()
    const neighbors = new Set<string>()
    const [prevOfFirst] = adjacentMonths(months[0]!)
    const [, nextOfLast] = adjacentMonths(months.at(-1)!)
    neighbors.add(prevOfFirst)
    neighbors.add(nextOfLast)
    for (const current of months) neighbors.delete(current)
    if (!neighbors.size) return
    const runPrefetch = () => {
      cancelIdlePrefetch = undefined
      if (
        !authenticated.value ||
        !opts.canReadCalendar.value ||
        session.value?.user.id !== actor ||
        opts.scope.value !== targetScope ||
        opts.zone.value !== currentZone
      ) {
        return
      }
      prefetchMonths(actor, targetScope, currentZone, [...neighbors])
      if (opts.canSwitchScope.value) {
        if (targetScope === 'personal') {
          prefetchMonths(actor, 'courses', currentZone, months)
        } else if (opts.rolesLoaded.value && (opts.isStaffOrAdmin.value || opts.isTeaching.value)) {
          prefetchMonths(actor, 'personal', currentZone, months)
        }
      }
    }
    if (typeof window.requestIdleCallback === 'function') {
      const handle = window.requestIdleCallback(runPrefetch, { timeout: 1500 })
      cancelIdlePrefetch = () => window.cancelIdleCallback(handle)
    } else {
      const timer = window.setTimeout(runPrefetch, 600)
      cancelIdlePrefetch = () => window.clearTimeout(timer)
    }
  }

  function prefetchStep(offset: number) {
    if (opts.compact() || !opts.actorId.value || !client || !opts.canReadCalendar.value || !offset) return
    const targets = opts.monthly.value
      ? [shiftIsoDayByMonths(opts.day.value, offset).slice(0, 7)]
      : monthsForDayRange(
          dayKey(localDay(opts.first.value, 7 * offset)),
          dayKey(localDay(opts.first.value, 7 * offset + 6)),
        )
    prefetchMonths(opts.actorId.value, opts.scope.value, opts.zone.value, targets)
  }

  watch(
    [
      () => agendaViewState.value.deniedKeys,
      () => bucketTasks.value.map((t) => JSON.stringify(t.queryKey)).join('|'),
    ],
    ([nextDenied]) => {
      const activeSet = new Set(bucketTasks.value.map((task) => JSON.stringify(task.queryKey)))
      cleanupStaleDeniedKeys(activeSet)
      const merged = new Map<string, QueryKey>()
      for (const key of lastDeniedKeys) merged.set(JSON.stringify(key), key)
      for (const key of nextDenied) merged.set(JSON.stringify(key), key)
      lastDeniedKeys = [...merged.values()]
    },
  )

  watch(
    [
      () => agendaViewState.value.allSettled,
      () => agendaViewState.value.hasFailures,
      opts.actorId,
      opts.scope,
      opts.zone,
      opts.canReadCalendar,
      () => opts.visibleMonths.value.join(','),
    ],
    ([settled, hasFailures, actor, currentScope, currentZone, allowed]) => {
      if (!settled || hasFailures || !actor || !client || !allowed) {
        clearIdlePrefetch()
        return
      }
      scheduleAdjacentPrefetch(actor, currentScope, currentZone, opts.visibleMonths.value)
    },
    { immediate: true },
  )

  onUnmounted(() => {
    clearIdlePrefetch()
    cleanupStaleDeniedKeys()
  })

  return {
    agendaViewState,
    refetchActive,
    prefetchStep,
  }
}
