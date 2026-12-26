import { QueryClient, type QueryKey } from '@tanstack/vue-query'
import { isReadErrorExhausted } from './read-retry'
import { clearRecentErrorRequestId } from './request-correlation'
import { accessDenied } from './scoped-rpc'

export const SWR_STALE_WINDOW_MS = 5 * 60_000
export const DEFAULT_QUERY_STALE_MS = 90_000
export const REFERENCE_QUERY_STALE_MS = 10 * 60_000
export const DEFAULT_QUERY_GC_MS = 30 * 60_000

const clearHooks = new Set<() => void>()
const invalidateDomainHooks = new Set<(prefixes: readonly string[]) => void>()
let clearEpoch = 0

function abortReason(signal: AbortSignal): unknown {
  return signal.reason ?? new DOMException('Aborted', 'AbortError')
}

function isAbortError(error: unknown): boolean {
  if (error instanceof DOMException && error.name === 'AbortError') return true
  return (
    typeof error === 'object' &&
    error !== null &&
    'name' in error &&
    String((error as { name?: unknown }).name) === 'AbortError'
  )
}

function isTimeoutError(error: unknown): boolean {
  if (error instanceof DOMException && error.name === 'TimeoutError') return true
  return (
    typeof error === 'object' &&
    error !== null &&
    'name' in error &&
    String((error as { name?: unknown }).name) === 'TimeoutError'
  )
}

function isZodError(error: unknown): boolean {
  if (typeof error !== 'object' || error === null) return false
  if ('name' in error && String((error as { name?: unknown }).name) === 'ZodError') return true
  return 'issues' in error && Array.isArray((error as { issues?: unknown }).issues)
}

function extractHttpStatus(error: unknown): number | undefined {
  if (typeof error !== 'object' || error === null) return undefined
  const record = error as { status?: unknown; statusCode?: unknown; code?: unknown; context?: unknown }
  for (const candidate of [record.status, record.statusCode]) {
    if (typeof candidate === 'number' && Number.isFinite(candidate)) return candidate
    if (typeof candidate === 'string' && /^\d{3}$/.test(candidate)) return Number(candidate)
  }
  if (typeof record.context === 'object' && record.context !== null && 'status' in record.context) {
    const status = (record.context as { status?: unknown }).status
    if (typeof status === 'number' && Number.isFinite(status)) return status
  }
  if (typeof record.code === 'string') {
    const match = /^PT(\d{3})$/.exec(record.code)
    if (match) return Number(match[1])
  }
  return undefined
}

/**
 * Retry policy for portal queries: retry ONLY transient HTTP 429/502/503/504 responses.
 * Never retry 401/403/404/400/408/409/422, timeouts, exhausted reads, access denials, Zod parse failures, or aborts.
 */
export function shouldRetryPortalQuery(failureCount: number, error: unknown): boolean {
  if (failureCount >= 2) return false
  if (
    isAbortError(error) ||
    isTimeoutError(error) ||
    isReadErrorExhausted(error) ||
    accessDenied(error) ||
    isZodError(error)
  ) {
    return false
  }
  const status = extractHttpStatus(error)
  if (status === undefined) return false
  if (
    status === 400 ||
    status === 401 ||
    status === 403 ||
    status === 404 ||
    status === 408 ||
    status === 409 ||
    status === 422
  ) {
    return false
  }
  return status === 429 || status === 502 || status === 503 || status === 504
}

/**
 * Shared in-memory TanStack Query client for the entire SPA.
 * Never persist private `/rest/v1/*` or `/functions/v1/*` responses to browser storage.
 */
export const portalQueryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: DEFAULT_QUERY_STALE_MS,
      gcTime: DEFAULT_QUERY_GC_MS,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
      retry: shouldRetryPortalQuery,
      retryDelay: (attempt) => {
        const base = Math.min(250 * 2 ** attempt, 1_000)
        return Math.round(base * (0.75 + Math.random() * 0.5))
      },
    },
    mutations: {
      retry: false,
    },
  },
})

/** Build a collision-free structured QueryKey always prefixed with `['portal', userId, permKey, ...]`. */
export function portalQueryKey(
  userId: string,
  permKey: string,
  ...parts: readonly unknown[]
): readonly ['portal', string, string, ...unknown[]] {
  return ['portal', userId, permKey, ...parts] as const
}

/** Build a user-scoped logical QueryKey for imperative domain helpers (`['portal', userId, '', logicalKey]`). */
export function portalDomainKey(
  userId: string,
  logicalKey: string,
): readonly ['portal', string, string, string] {
  return ['portal', userId, '', logicalKey] as const
}

export function registerPortalCacheClearHook(cb: () => void): () => void {
  clearHooks.add(cb)
  return () => {
    clearHooks.delete(cb)
  }
}

export function registerPortalDomainInvalidationHook(cb: (prefixes: readonly string[]) => void): () => void {
  invalidateDomainHooks.add(cb)
  return () => {
    invalidateDomainHooks.delete(cb)
  }
}

function queryKeySegments(queryKey: QueryKey): string[] {
  if (!Array.isArray(queryKey) || queryKey[0] !== 'portal') return []
  const segments: string[] = []
  for (const part of queryKey.slice(2)) {
    if (typeof part === 'string' && part.length > 0) {
      segments.push(part)
    }
  }
  return segments
}

function prefixVariants(prefix: string): readonly string[] {
  if (prefix === 'dashboard') return ['dashboard', 'dashboard:']
  if (prefix === 'course-') return ['course-', 'course:']
  if (prefix === 'course:') return ['course:', 'course-']
  return [prefix]
}

function matchesPrefix(queryKey: QueryKey, prefix: string): boolean {
  if (!prefix) return Array.isArray(queryKey) && queryKey[0] === 'portal'
  const segments = queryKeySegments(queryKey)
  const variants = prefixVariants(prefix)
  return segments.some((seg) => variants.some((variant) => seg.startsWith(variant)))
}

function matchesDomainPrefix(queryKey: QueryKey, prefixes: readonly string[]): boolean {
  const segments = queryKeySegments(queryKey)
  if (!segments.length) return false
  return prefixes.some((prefix) => {
    if (!prefix) return true
    const variants = prefixVariants(prefix)
    return segments.some((key) =>
      variants.some(
        (variant) =>
          key.startsWith(variant) ||
          key.startsWith(`sr:${variant}`) ||
          (key.startsWith('cq:') && key.includes(`:${variant}`)),
      ),
    )
  })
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

export interface PortalFetchOptions {
  userId: string
  permKey?: string
  key: string | readonly unknown[]
  ttlMs: number
  force?: boolean
  retry?: boolean
  signal?: AbortSignal
}

function resolveKey(userId: string, permKey: string | undefined, key: string | readonly unknown[]): QueryKey {
  if (typeof key === 'string') {
    return portalQueryKey(userId, permKey ?? '', key)
  }
  return portalQueryKey(userId, permKey ?? '', ...key)
}

/**
 * Imperative deduplicated query read backed by the shared in-memory `portalQueryClient`.
 * Discards results if `clearPortalQueries()` runs while the request is in flight.
 */
export function fetchPortalQuery<T>(
  options: PortalFetchOptions,
  loader: (signal: AbortSignal) => Promise<T>,
): Promise<T> {
  if (options.signal?.aborted) {
    return Promise.reject(abortReason(options.signal))
  }
  const queryKey = resolveKey(options.userId, options.permKey, options.key)
  const epoch = clearEpoch

  if (options.force) {
    portalQueryClient.removeQueries({ queryKey, exact: true })
  }

  const effectiveStale = options.ttlMs > 0 ? options.ttlMs : 0
  const effectiveGc = Math.max(effectiveStale, DEFAULT_QUERY_GC_MS)

  const pending = portalQueryClient
    .fetchQuery<T>({
      queryKey,
      staleTime: effectiveStale,
      gcTime: effectiveGc,
      retry: options.retry === true ? shouldRetryPortalQuery : false,
      queryFn: async ({ signal }) => {
        const result = await loader(signal)
        if (epoch !== clearEpoch) {
          throw new DOMException('Cache cleared', 'AbortError')
        }
        return result
      },
    })
    .then(
      (value) => {
        if (epoch !== clearEpoch) {
          portalQueryClient.removeQueries({ queryKey, exact: true })
          throw new DOMException('Cache cleared', 'AbortError')
        }
        if (options.ttlMs <= 0) {
          portalQueryClient.removeQueries({ queryKey, exact: true })
        }
        return value
      },
      (error) => {
        if (accessDenied(error) && epoch === clearEpoch) {
          portalQueryClient.removeQueries({ queryKey, exact: true })
        }
        throw error
      },
    )

  return withCallerSignal(pending, options.signal)
}

/** Synchronously read a cached value if present and within `maxAgeMs`. */
export function peekPortalQuery<T>(
  queryKey: QueryKey,
  maxAgeMs = DEFAULT_QUERY_STALE_MS + SWR_STALE_WINDOW_MS,
): T | undefined {
  const state = portalQueryClient.getQueryState<T>(queryKey)
  if (!state || state.data === undefined) return undefined
  if (maxAgeMs >= 0 && state.dataUpdatedAt > 0 && Date.now() - state.dataUpdatedAt >= maxAgeMs) {
    return undefined
  }
  return state.data
}

export function setPortalQueryData<T>(queryKey: QueryKey, value: T): void {
  portalQueryClient.setQueryData<T>(queryKey, value)
}

export function removePortalQuery(queryKey: QueryKey): void {
  portalQueryClient.removeQueries({ queryKey, exact: true })
}

/**
 * Stale-while-revalidate read backed by `portalQueryClient`:
 * - Fresh hit (`age < ttlMs`): returns cached data immediately.
 * - Stale hit (`age < ttlMs + SWR_STALE_WINDOW_MS`): returns cached data immediately and
 *   deduplicates background revalidation, calling `onBackgroundUpdate` on success.
 * - Miss or expired: fetches and returns resolved value. Evicts on `accessDenied`.
 */
export function swrPortalQuery<T>(
  queryKey: QueryKey,
  ttlMs: number,
  loader: (signal: AbortSignal) => Promise<T>,
  onBackgroundUpdate?: (value: T) => void,
  callerSignal?: AbortSignal,
): Promise<T> {
  if (callerSignal?.aborted) {
    return Promise.reject(abortReason(callerSignal))
  }
  const epoch = clearEpoch
  const state = portalQueryClient.getQueryState<T>(queryKey)
  const gcTime = Math.max(Math.max(0, ttlMs) + SWR_STALE_WINDOW_MS, DEFAULT_QUERY_GC_MS)

  if (state && state.data !== undefined && state.dataUpdatedAt > 0) {
    const age = Date.now() - state.dataUpdatedAt
    if (age < ttlMs) {
      return Promise.resolve(state.data)
    }
    if (age < Math.max(0, ttlMs) + SWR_STALE_WINDOW_MS) {
      const staleSnapshot = state.data
      void portalQueryClient
        .fetchQuery<T>({
          queryKey,
          staleTime: 0,
          gcTime,
          retry: false,
          queryFn: async ({ signal }) => {
            const fresh = await loader(signal)
            if (epoch !== clearEpoch) {
              throw new DOMException('Cache cleared', 'AbortError')
            }
            return fresh
          },
        })
        .then(
          (fresh) => {
            if (epoch !== clearEpoch || !onBackgroundUpdate) return
            try {
              onBackgroundUpdate(fresh)
            } catch {
              // Observer errors must not trigger unhandled rejections.
            }
          },
          (error) => {
            if (accessDenied(error) && epoch === clearEpoch) {
              portalQueryClient.removeQueries({ queryKey, exact: true })
            }
          },
        )
      return Promise.resolve(staleSnapshot)
    }
  }

  const pending = portalQueryClient
    .fetchQuery<T>({
      queryKey,
      staleTime: Math.max(0, ttlMs),
      gcTime,
      retry: false,
      queryFn: async ({ signal }) => {
        const result = await loader(signal)
        if (epoch !== clearEpoch) {
          throw new DOMException('Cache cleared', 'AbortError')
        }
        return result
      },
    })
    .then(
      (value) => {
        if (epoch !== clearEpoch) {
          portalQueryClient.removeQueries({ queryKey, exact: true })
          throw new DOMException('Cache cleared', 'AbortError')
        }
        return value
      },
      (error) => {
        if (accessDenied(error) && epoch === clearEpoch) {
          portalQueryClient.removeQueries({ queryKey, exact: true })
        }
        throw error
      },
    )

  return withCallerSignal(pending, callerSignal)
}

export function invalidatePortalQueries(prefix?: string): void {
  const predicate = (query: { queryKey: QueryKey }) => matchesPrefix(query.queryKey, prefix ?? '')
  portalQueryClient.removeQueries({
    predicate: (query) => predicate(query) && query.state.fetchStatus !== 'fetching',
    type: 'inactive',
  })
  void portalQueryClient.invalidateQueries({ predicate, refetchType: 'active' })
}

export function invalidatePortalQueriesForUser(userId: string, prefix?: string): void {
  const predicate = (query: { queryKey: QueryKey }) => {
    if (!Array.isArray(query.queryKey) || query.queryKey[0] !== 'portal') return false
    if (query.queryKey[1] !== userId) return false
    if (!prefix) return true
    return matchesPrefix(query.queryKey, prefix)
  }
  portalQueryClient.removeQueries({
    predicate: (query) => predicate(query) && query.state.fetchStatus !== 'fetching',
    type: 'inactive',
  })
  void portalQueryClient.invalidateQueries({ predicate, refetchType: 'active' })
}

/**
 * Invalidate domain caches across direct keys, `sr:` (`useScopedRead`) keys, and `cq:` (`useCourseQuery`) keys.
 */
export function invalidateDomainQueries(...prefixes: string[]): void {
  if (!prefixes.length) {
    invalidatePortalQueries()
    return
  }
  const predicate = (query: { queryKey: QueryKey }) => matchesDomainPrefix(query.queryKey, prefixes)
  portalQueryClient.removeQueries({
    predicate: (query) => predicate(query) && query.state.fetchStatus !== 'fetching',
    type: 'inactive',
  })
  void portalQueryClient.invalidateQueries({ predicate, refetchType: 'active' })
  for (const hook of invalidateDomainHooks) {
    try {
      hook(prefixes)
    } catch {
      // Listener errors must not block invalidation.
    }
  }
}

/**
 * Security invariant: call immediately on logout, token loss, access denial, or user switch.
 * Cancels all in-flight queries and clears all cached data from memory.
 */
export function clearPortalQueries(): void {
  clearEpoch++
  clearRecentErrorRequestId()
  void portalQueryClient.cancelQueries()
  portalQueryClient.clear()
  for (const hook of clearHooks) {
    try {
      hook()
    } catch {
      // Listener errors must not block cache clearing.
    }
  }
}

export function portalQueryCacheStats(): { entries: number; inflight: number } {
  const all = portalQueryClient.getQueryCache().getAll()
  let entries = 0
  let inflight = 0
  for (const query of all) {
    if (query.state.data !== undefined) entries++
    if (query.state.fetchStatus === 'fetching') inflight++
  }
  return { entries, inflight }
}

export type BootstrapCacheResource =
  | 'portal_access'
  | 'get_my_permissions'
  | 'installation_capabilities'
  | 'session_directory'
  | 'dashboard_preferences'
  | 'profile_avatar'

export interface BootstrapSeedPayload {
  access: boolean
  permissions: readonly string[]
  capabilities: Record<string, unknown>
  directory: readonly string[] | null
  preferences: {
    widget_order: string[]
    hidden_widgets: string[]
    version: number
  } | null
  avatar: {
    version_id: string
    updated_at: string
  } | null
}

/** Build the actor-scoped Vue-Query key used by boot seeding and composables. */
export function portalBootstrapKey(
  userId: string,
  resource: BootstrapCacheResource,
  ...extra: readonly unknown[]
): readonly ['portal', string, string, ...unknown[]] {
  return portalQueryKey(userId, '', `bootstrap:${resource}`, ...extra)
}

/** Seed all 6 bootstrap entries (and the dashboard layout observer key) from one RPC payload. */
export function seedBootstrapQueryData(userId: string, permKey: string, payload: BootstrapSeedPayload): void {
  if (!userId) return
  setPortalQueryData(portalBootstrapKey(userId, 'portal_access'), payload.access)
  setPortalQueryData(portalBootstrapKey(userId, 'get_my_permissions'), [...payload.permissions])
  setPortalQueryData(portalBootstrapKey(userId, 'installation_capabilities'), payload.capabilities)
  if (payload.directory !== null) {
    setPortalQueryData(portalBootstrapKey(userId, 'session_directory', 'roles'), [...payload.directory])
  }
  if (payload.preferences !== null) {
    setPortalQueryData(portalBootstrapKey(userId, 'dashboard_preferences'), payload.preferences)
    setPortalQueryData(portalQueryKey(userId, permKey, 'sr:dashboard:layout', userId), payload.preferences)
  }
  setPortalQueryData(portalBootstrapKey(userId, 'profile_avatar'), payload.avatar)
}

export interface OptimisticMutationContext<TData> {
  previous: TData | undefined
}

/**
 * Build reusable optimistic-update + rollback handlers for TanStack mutations
 * (e.g. notification read flags, readiness checklist toggles, bookmarks, task states).
 */
export function createOptimisticMutationOptions<TData, TVariables>(config: {
  queryKey: QueryKey | ((variables: TVariables) => QueryKey)
  updater: (current: TData | undefined, variables: TVariables) => TData | undefined
  invalidatePrefixes?: readonly string[]
}) {
  const resolve = (variables: TVariables): QueryKey =>
    typeof config.queryKey === 'function' ? config.queryKey(variables) : config.queryKey
  return {
    async onMutate(variables: TVariables): Promise<OptimisticMutationContext<TData>> {
      const queryKey = resolve(variables)
      await portalQueryClient.cancelQueries({ queryKey, exact: true })
      const previous = portalQueryClient.getQueryData<TData>(queryKey)
      const next = config.updater(previous, variables)
      if (next !== undefined) {
        portalQueryClient.setQueryData<TData>(queryKey, next)
      }
      return { previous }
    },
    onError(_error: unknown, variables: TVariables, context?: OptimisticMutationContext<TData>): void {
      if (!context) return
      const queryKey = resolve(variables)
      if (context.previous === undefined) {
        portalQueryClient.removeQueries({ queryKey, exact: true })
      } else {
        portalQueryClient.setQueryData<TData>(queryKey, context.previous)
      }
    },
    onSettled(): void {
      if (config.invalidatePrefixes?.length) {
        invalidateDomainQueries(...config.invalidatePrefixes)
      }
    },
  }
}
