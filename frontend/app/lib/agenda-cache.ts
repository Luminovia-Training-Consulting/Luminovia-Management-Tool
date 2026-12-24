import type { Query, QueryKey } from '@tanstack/vue-query'
import type { Appointment } from './agenda'
import { monthDays } from './agenda-display'
import { agendaRange } from './agenda-tools'
import {
  DEFAULT_QUERY_GC_MS,
  SWR_STALE_WINDOW_MS,
  invalidatePortalQueries,
  invalidatePortalQueriesForUser,
  portalQueryClient,
  portalQueryKey,
  registerPortalDomainInvalidationHook,
  removePortalQuery,
  setPortalQueryData,
} from './query-client'
import { accessDenied } from './scoped-rpc'

export type AgendaScope = 'personal' | 'courses'
export type AgendaSourceName = 'personal' | 'assignments' | 'courses' | 'events'
export type AgendaCacheState = 'fresh' | 'stale' | 'miss'

export interface AgendaBucketKeyParams {
  actor: string
  scope: AgendaScope
  zone: string
  month: string
  permKey?: string
}

export interface AgendaSourceKeyParams extends AgendaBucketKeyParams {
  source: AgendaSourceName
}

export interface AgendaCacheSnapshot {
  state: AgendaCacheState
  rows: Appointment[]
  fetchedAt?: number
}

export interface LoadAgendaSourceOptions extends AgendaSourceKeyParams {
  loader: (signal: AbortSignal) => Promise<Appointment[]>
  ttlMs?: number
  staleWindowMs?: number
  force?: boolean
  background?: boolean
  signal?: AbortSignal
}

export const AGENDA_FRESH_TTL_MS = 30_000
export const AGENDA_STALE_WINDOW_MS = SWR_STALE_WINDOW_MS

const MONTH_PATTERN = /^\d{4}-(0[1-9]|1[0-2])$/

function sourceNamesForScope(scope: AgendaScope): readonly AgendaSourceName[] {
  return scope === 'courses' ? ['courses', 'events'] : ['personal', 'assignments']
}

export function agendaSourceNames(scope: AgendaScope): readonly AgendaSourceName[] {
  return sourceNamesForScope(scope)
}

/** Build a structured in-memory TanStack QueryKey for a single agenda month/source bucket. */
export function agendaBucketQueryKey(
  userId: string,
  permKey: string,
  scope: AgendaScope,
  monthKey: string,
  source: AgendaSourceName,
  zone?: string,
): readonly ['portal', string, string, ...unknown[]] {
  return zone !== undefined
    ? portalQueryKey(userId, permKey, 'agenda', scope, monthKey, source, zone)
    : portalQueryKey(userId, permKey, 'agenda', scope, monthKey, source)
}

function keyForParams(params: AgendaSourceKeyParams) {
  return agendaBucketQueryKey(
    params.actor,
    params.permKey ?? '',
    params.scope,
    params.month,
    params.source,
    params.zone,
  )
}

function isAgendaQueryKey(queryKey: QueryKey): boolean {
  return Array.isArray(queryKey) && queryKey[0] === 'portal' && queryKey[3] === 'agenda'
}

function isAgendaQuery(query: Query): boolean {
  return isAgendaQueryKey(query.queryKey)
}

function abortReason(signal: AbortSignal): unknown {
  return signal.reason ?? new DOMException('Aborted', 'AbortError')
}

function withCallerSignal<T>(promise: Promise<T>, callerSignal?: AbortSignal): Promise<T> {
  if (!callerSignal) return promise
  if (callerSignal.aborted) return Promise.reject(abortReason(callerSignal))
  return new Promise<T>((resolve, reject) => {
    let settled = false
    const onAbort = () => {
      if (settled) return
      settled = true
      callerSignal.removeEventListener('abort', onAbort)
      reject(abortReason(callerSignal))
    }
    callerSignal.addEventListener('abort', onAbort, { once: true })
    promise.then(
      (value) => {
        if (settled) return
        settled = true
        callerSignal.removeEventListener('abort', onAbort)
        resolve(value)
      },
      (error) => {
        if (settled) return
        settled = true
        callerSignal.removeEventListener('abort', onAbort)
        reject(error)
      },
    )
  })
}

export function appointmentIdentity(row: Appointment): string {
  return `${row.job ? 'job:' : ''}${row.id}`
}

/** Keep only rows overlapping [from, to), deduplicated by identity and sorted chronologically. */
export function sliceAppointmentsToRange(rows: readonly Appointment[], from: Date, to: Date): Appointment[] {
  const fromMs = from.getTime()
  const toMs = to.getTime()
  const seen = new Set<string>()
  const out: Appointment[] = []
  for (const row of rows) {
    const startMs = Date.parse(row.start)
    const endMs = Date.parse(row.end)
    if (!Number.isFinite(startMs) || !Number.isFinite(endMs)) continue
    if (startMs >= toMs || endMs <= fromMs) continue
    const key = appointmentIdentity(row)
    if (seen.has(key)) continue
    seen.add(key)
    out.push(row)
  }
  out.sort((a, b) => Date.parse(a.start) - Date.parse(b.start))
  return out
}

export function shiftMonth(month: string, offset: number): string {
  if (!MONTH_PATTERN.test(month)) throw new Error('invalid_month')
  const year = Number(month.slice(0, 4))
  const index = Number(month.slice(5, 7)) - 1 + offset
  const targetYear = year + Math.floor(index / 12)
  const targetMonth = ((index % 12) + 12) % 12
  return `${String(targetYear).padStart(4, '0')}-${String(targetMonth + 1).padStart(2, '0')}`
}

export function adjacentMonths(month: string): [string, string] {
  return [shiftMonth(month, -1), shiftMonth(month, 1)]
}

/** Return sorted unique YYYY-MM keys covering the inclusive local ISO day span [fromDay, toDay]. */
export function monthsForDayRange(fromDay: string, toDay: string): string[] {
  const startMonth = fromDay.slice(0, 7)
  const endMonth = toDay.slice(0, 7)
  if (!MONTH_PATTERN.test(startMonth) || !MONTH_PATTERN.test(endMonth) || startMonth > endMonth) {
    return []
  }
  const result: string[] = []
  let current = startMonth
  for (let i = 0; i < 24; i++) {
    result.push(current)
    if (current === endMonth) break
    current = shiftMonth(current, 1)
  }
  return result
}

export function monthWindowBounds(month: string, zone: string): { start: Date; end: Date } {
  const days = monthDays(month)
  return agendaRange(days[0]!, days.at(-1)!, zone)
}

/** Read an in-memory agenda bucket snapshot from `portalQueryClient` without browser storage persistence. */
export function peekAgendaBucket(
  queryKey: QueryKey,
  ttlMs = AGENDA_FRESH_TTL_MS,
  staleWindowMs = AGENDA_STALE_WINDOW_MS,
): AgendaCacheSnapshot {
  const state = portalQueryClient.getQueryState<Appointment[]>(queryKey)
  if (!state || state.data === undefined || state.dataUpdatedAt <= 0) {
    return { state: 'miss', rows: [] }
  }
  const age = Date.now() - state.dataUpdatedAt
  if (age >= ttlMs + staleWindowMs) {
    removePortalQuery(queryKey)
    return { state: 'miss', rows: [] }
  }
  return {
    state: age < ttlMs ? 'fresh' : 'stale',
    rows: state.data,
    fetchedAt: state.dataUpdatedAt,
  }
}

export function setAgendaBucket(queryKey: QueryKey, rows: readonly Appointment[]): void {
  setPortalQueryData<Appointment[]>(queryKey, [...rows])
}

export function removeAgendaBucket(queryKey: QueryKey): void {
  removePortalQuery(queryKey)
}

export function peekAgendaSource(
  params: AgendaSourceKeyParams,
  ttlMs = AGENDA_FRESH_TTL_MS,
  staleWindowMs = AGENDA_STALE_WINDOW_MS,
): AgendaCacheSnapshot {
  return peekAgendaBucket(keyForParams(params), ttlMs, staleWindowMs)
}

export function writeAgendaSource(params: AgendaSourceKeyParams, rows: readonly Appointment[]): void {
  setAgendaBucket(keyForParams(params), rows)
}

export function evictAgendaSource(params: AgendaSourceKeyParams): void {
  removeAgendaBucket(keyForParams(params))
}

/**
 * Deduplicate and cache a single month/source read strictly in memory via `portalQueryClient`.
 * Preserves existing cached rows on transient failures and evicts them on `accessDenied`.
 */
export function loadAgendaSource(options: LoadAgendaSourceOptions): Promise<Appointment[]> {
  if (options.signal?.aborted) {
    return Promise.reject(abortReason(options.signal))
  }
  const ttlMs = options.ttlMs ?? AGENDA_FRESH_TTL_MS
  const staleWindowMs = options.staleWindowMs ?? AGENDA_STALE_WINDOW_MS
  const params: AgendaSourceKeyParams = {
    actor: options.actor,
    permKey: options.permKey,
    scope: options.scope,
    zone: options.zone,
    month: options.month,
    source: options.source,
  }
  const queryKey = keyForParams(params)
  const gcTime = Math.max(Math.max(0, ttlMs) + Math.max(0, staleWindowMs), DEFAULT_QUERY_GC_MS)

  const pending = portalQueryClient
    .fetchQuery<Appointment[]>({
      queryKey,
      staleTime: options.force ? 0 : Math.max(0, ttlMs),
      gcTime,
      retry: false,
      queryFn: async ({ signal }) => {
        const rows = await options.loader(signal)
        if (ttlMs > 0) {
          const bounds = monthWindowBounds(params.month, params.zone)
          return sliceAppointmentsToRange(rows, bounds.start, bounds.end)
        }
        return rows
      },
    })
    .then(
      (rows) => {
        if (ttlMs <= 0) {
          removePortalQuery(queryKey)
        }
        return rows
      },
      (error) => {
        if (accessDenied(error)) {
          removePortalQuery(queryKey)
        }
        throw error
      },
    )

  return withCallerSignal(pending, options.signal)
}

export function invalidateAgendaQueries(actor?: string): void {
  if (actor) {
    invalidatePortalQueriesForUser(actor, 'agenda')
    return
  }
  invalidatePortalQueries('agenda')
}

export function invalidateAgendaCache(actor?: string): void {
  invalidateAgendaQueries(actor)
}

export function clearAgendaCache(): void {
  void portalQueryClient.cancelQueries({ predicate: isAgendaQuery })
  portalQueryClient.removeQueries({ predicate: isAgendaQuery })
}

export function agendaCacheStats(): { entries: number; inflight: number } {
  const all = portalQueryClient.getQueryCache().getAll()
  let entries = 0
  let inflight = 0
  for (const query of all) {
    if (!isAgendaQuery(query)) continue
    if (query.state.data !== undefined) entries++
    if (query.state.fetchStatus === 'fetching') inflight++
  }
  return { entries, inflight }
}

function shouldInvalidateAliasPrefixes(prefixes: readonly string[]): boolean {
  return prefixes.some((prefix) => {
    const normalized = prefix.trim().toLowerCase()
    return normalized === 'calendar' || normalized.startsWith('calendar:') || normalized.startsWith('agenda-')
  })
}

registerPortalDomainInvalidationHook((prefixes) => {
  if (shouldInvalidateAliasPrefixes(prefixes)) {
    invalidateAgendaQueries()
  }
})
