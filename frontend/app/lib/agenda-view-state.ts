import type { QueryKey } from '@tanstack/vue-query'
import type { Appointment } from '~/lib/agenda'
import { sliceAppointmentsToRange, type AgendaSourceName } from '~/lib/agenda-cache'
import { emptyAgendaMessage, formatAgendaSourceList } from '~/lib/agenda-ics'
import { accessDenied } from '~/lib/scoped-rpc'

export interface AgendaBucketTaskRef {
  source: AgendaSourceName
  queryKey: readonly ['portal', string, string, ...unknown[]]
}

export interface AgendaQueryResultLike {
  isFetching: boolean
  isError: boolean
  isPending: boolean
  error: unknown
  data: Appointment[] | undefined
}

export function aggregateAgendaViewState(opts: {
  hasActorAndClient: boolean
  tasks: readonly AgendaBucketTaskRef[]
  results: readonly (AgendaQueryResultLike | undefined)[]
  range: { start: Date; end: Date }
  shared: boolean
}) {
  if (!opts.hasActorAndClient) {
    return {
      items: [] as Appointment[],
      hydrating: false,
      status: 'denied' as 'loading' | 'unavailable' | 'denied' | 'empty' | undefined,
      message: undefined as string | undefined,
      warning: '',
      warningCanRetry: false,
      allSettled: false,
      hasFailures: false,
      allDenied: false,
      deniedKeys: [] as QueryKey[],
    }
  }
  const rawRows: Appointment[] = []
  const failures: unknown[] = []
  const failedSources = new Set<AgendaSourceName>()
  const failedDeniedSources = new Set<AgendaSourceName>()
  const failedTransientSources = new Set<AgendaSourceName>()
  const deniedKeys: QueryKey[] = []
  let fulfilledOrCachedCount = 0
  let anyFetching = false
  let anyPending = false

  for (let i = 0; i < opts.tasks.length; i++) {
    const task = opts.tasks[i]!
    const q = opts.results[i]
    if (!q) {
      anyPending = true
      continue
    }
    if (q.isFetching) anyFetching = true
    if (q.isError) {
      failures.push(q.error)
      failedSources.add(task.source)
      if (accessDenied(q.error)) {
        failedDeniedSources.add(task.source)
        deniedKeys.push(task.queryKey)
      } else {
        failedTransientSources.add(task.source)
        if (q.data !== undefined) rawRows.push(...q.data)
      }
      continue
    }
    if (q.isPending) {
      anyPending = true
      continue
    }
    if (q.data !== undefined) {
      fulfilledOrCachedCount++
      rawRows.push(...q.data)
    }
  }

  const scopedItems = sliceAppointmentsToRange(rawRows, opts.range.start, opts.range.end)
  const allDenied = failures.length > 0 && failures.every((reason) => accessDenied(reason))
  const allSettled = opts.tasks.length > 0 && !anyFetching && !anyPending

  let nextStatus: 'loading' | 'unavailable' | 'denied' | 'empty' | undefined
  let nextMessage: string | undefined
  let warning = ''
  let warningCanRetry = false

  if (failures.length) {
    const hasDataOrSuccess = fulfilledOrCachedCount > 0 || scopedItems.length > 0
    const failedLabel = formatAgendaSourceList(failedSources)
    const transientLabel = formatAgendaSourceList(failedTransientSources)
    const deniedLabel = formatAgendaSourceList(failedDeniedSources)
    if (hasDataOrSuccess) {
      nextStatus = undefined
      warningCanRetry = failedTransientSources.size > 0
      if (failedDeniedSources.size && failedTransientSources.size) {
        warning = `${transientLabel} konnten nicht geladen werden. Kein Zugriff auf ${deniedLabel}. Vorhandene Termine bleiben sichtbar.`
      } else if (allDenied) {
        warning = `Kein Zugriff auf ${deniedLabel}. Vorhandene Termine bleiben sichtbar.`
      } else {
        warning = `${transientLabel} konnten nicht geladen werden. Vorhandene Termine bleiben sichtbar.`
      }
    } else if (anyPending) {
      nextStatus = 'loading'
    } else {
      nextStatus = allDenied ? 'denied' : 'unavailable'
      nextMessage = allDenied
        ? `Kein Zugriff auf ${failedLabel}.`
        : `${failedLabel} konnten nicht geladen werden.`
    }
  } else if (anyPending) {
    nextStatus = 'loading'
  } else if (!scopedItems.length) {
    nextStatus = 'empty'
    nextMessage = emptyAgendaMessage(opts.shared)
  }

  return {
    items: scopedItems,
    hydrating: anyFetching,
    status: nextStatus,
    message: nextMessage,
    warning,
    warningCanRetry,
    allSettled,
    hasFailures: failures.length > 0,
    allDenied,
    deniedKeys,
  }
}
