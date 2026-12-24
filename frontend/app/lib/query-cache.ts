import { accessDenied } from './scoped-rpc'

export interface CachedReadOptions {
  userId: string
  key: string
  ttlMs: number
  force?: boolean
  signal?: AbortSignal
}

interface CacheEntry {
  userId: string
  key: string
  value: unknown
  expiresAt: number
  staleUntil: number
}

interface InflightEntry {
  userId: string
  key: string
  epoch: number
  invalidated: boolean
  background: boolean
  controller: AbortController
  waiters: number
  settled: boolean
  promise: Promise<unknown>
}

const MAX_ENTRIES = 120
export const SWR_STALE_WINDOW_MS = 5 * 60_000

const entries = new Map<string, CacheEntry>()
const inflight = new Map<string, InflightEntry>()
const clearHooks = new Set<() => void>()
const invalidateDomainHooks = new Set<(prefixes: readonly string[]) => void>()
let globalEpoch = 0

export function onClearQueryCache(cb: () => void): () => void {
  clearHooks.add(cb)
  return () => {
    clearHooks.delete(cb)
  }
}

export function onInvalidateDomainCache(cb: (prefixes: readonly string[]) => void): () => void {
  invalidateDomainHooks.add(cb)
  return () => {
    invalidateDomainHooks.delete(cb)
  }
}

/** Compute a deterministic FNV-1a identifier for a reader function when no explicit cacheKey is set. */
export function hashReader(fn: (...args: never[]) => unknown): string {
  const source = `${fn.name}:${Function.prototype.toString.call(fn)}`
  let hash = 0x811c9dc5
  for (let i = 0; i < source.length; i++) {
    hash ^= source.charCodeAt(i)
    hash = Math.imul(hash, 0x01000193)
  }
  return (hash >>> 0).toString(16)
}

function makeCacheKey(userId: string, key: string): string {
  return `${userId.length}:${userId}::${key}`
}

/** Build a collision-free cache key bound to a specific user ID for swrRead/peekCached. */
export function scopedCacheKey(userId: string, key: string): string {
  return makeCacheKey(userId, key)
}

function parseScopedKey(cacheKey: string): { userId: string; logicalKey: string } {
  const colon = cacheKey.indexOf(':')
  if (colon > 0) {
    const lengthText = cacheKey.slice(0, colon)
    if (/^\d+$/.test(lengthText)) {
      const length = Number(lengthText)
      const userStart = colon + 1
      const separatorStart = userStart + length
      if (cacheKey.slice(separatorStart, separatorStart + 2) === '::') {
        return {
          userId: cacheKey.slice(userStart, separatorStart),
          logicalKey: cacheKey.slice(separatorStart + 2),
        }
      }
    }
  }
  return { userId: '', logicalKey: cacheKey }
}

function abortReason(signal: AbortSignal): unknown {
  return signal.reason ?? new DOMException('Aborted', 'AbortError')
}

function setCacheEntry(cacheKey: string, entry: CacheEntry): void {
  entries.delete(cacheKey)
  entries.set(cacheKey, entry)
  while (entries.size > MAX_ENTRIES) {
    const oldest = entries.keys().next().value
    if (oldest === undefined) break
    entries.delete(oldest)
  }
}

function attachWaiter<T>(cacheKey: string, record: InflightEntry, callerSignal?: AbortSignal): Promise<T> {
  record.waiters++
  if (!callerSignal) {
    let released = false
    return (record.promise as Promise<T>).finally(() => {
      if (released) return
      released = true
      record.waiters--
    })
  }
  return new Promise<T>((resolve, reject) => {
    let done = false
    const detach = () => {
      callerSignal.removeEventListener('abort', onAbort)
    }
    const onAbort = () => {
      if (done) return
      done = true
      detach()
      record.waiters--
      if (record.waiters === 0 && !record.settled && !record.background) {
        if (inflight.get(cacheKey) === record) {
          inflight.delete(cacheKey)
        }
        record.invalidated = true
        record.controller.abort(abortReason(callerSignal))
      }
      reject(abortReason(callerSignal))
    }
    callerSignal.addEventListener('abort', onAbort, { once: true })
    ;(record.promise as Promise<T>).then(
      (value) => {
        if (done) return
        done = true
        detach()
        record.waiters--
        resolve(value)
      },
      (reason) => {
        if (done) return
        done = true
        detach()
        record.waiters--
        reject(reason)
      },
    )
  })
}

function getOrStartInflight<T>(
  cacheKey: string,
  userId: string,
  logicalKey: string,
  ttlMs: number,
  staleWindowMs: number,
  loader: (signal: AbortSignal) => Promise<T>,
  background = false,
): InflightEntry {
  const existing = inflight.get(cacheKey)
  if (existing) return existing

  const controller = new AbortController()
  const created: InflightEntry = {
    userId,
    key: logicalKey,
    epoch: globalEpoch,
    invalidated: false,
    background,
    controller,
    waiters: 0,
    settled: false,
    promise: Promise.resolve(),
  }
  inflight.set(cacheKey, created)

  let raw: Promise<T>
  try {
    raw = Promise.resolve(loader(controller.signal))
  } catch (error) {
    raw = Promise.reject(error)
  }

  created.promise = raw
    .then((value) => {
      if (
        !created.invalidated &&
        created.epoch === globalEpoch &&
        inflight.get(cacheKey) === created &&
        ttlMs > 0
      ) {
        const expiresAt = Date.now() + ttlMs
        setCacheEntry(cacheKey, {
          userId,
          key: logicalKey,
          value,
          expiresAt,
          staleUntil: expiresAt + Math.max(0, staleWindowMs),
        })
      }
      return value
    })
    .finally(() => {
      created.settled = true
      if (inflight.get(cacheKey) === created) {
        inflight.delete(cacheKey)
      }
    })

  return created
}

export function cachedRead<T>(
  options: CachedReadOptions,
  loader: (signal: AbortSignal) => Promise<T>,
): Promise<T> {
  if (options.signal?.aborted) {
    return Promise.reject(abortReason(options.signal))
  }
  const cacheKey = makeCacheKey(options.userId, options.key)
  const now = Date.now()

  if (options.force) {
    entries.delete(cacheKey)
    const previous = inflight.get(cacheKey)
    if (previous) {
      previous.invalidated = true
      inflight.delete(cacheKey)
    }
  } else {
    const cached = entries.get(cacheKey)
    if (cached) {
      if (cached.expiresAt > now) {
        entries.delete(cacheKey)
        entries.set(cacheKey, cached)
        return Promise.resolve(cached.value as T)
      }
      entries.delete(cacheKey)
    }
  }

  const record = getOrStartInflight(cacheKey, options.userId, options.key, options.ttlMs, 0, loader)
  return attachWaiter<T>(cacheKey, record, options.signal)
}

/** Return a cached value if it is still within its fresh TTL or SWR stale window. */
export function peekCached<T>(key: string): T | undefined {
  const cached = entries.get(key)
  if (!cached) return undefined
  if (cached.staleUntil <= Date.now()) {
    entries.delete(key)
    return undefined
  }
  entries.delete(key)
  entries.set(key, cached)
  return cached.value as T
}

/**
 * Stale-while-revalidate read:
 * - Fresh hit: returns cached value immediately without calling loader.
 * - Stale hit (within 5 minutes after TTL): returns stale value immediately and
 *   deduplicates a background revalidation, calling `onBackgroundUpdate` on success.
 * - Miss/expired: waits for loader and caches only fulfilled values.
 */
export function swrRead<T>(
  key: string,
  ttlMs: number,
  loader: (signal: AbortSignal) => Promise<T>,
  onBackgroundUpdate?: (value: T) => void,
  callerSignal?: AbortSignal,
): Promise<T> {
  if (callerSignal?.aborted) {
    return Promise.reject(abortReason(callerSignal))
  }
  const { userId, logicalKey } = parseScopedKey(key)
  const now = Date.now()
  const cached = entries.get(key)

  if (cached) {
    if (cached.expiresAt > now) {
      entries.delete(key)
      entries.set(key, cached)
      return Promise.resolve(cached.value as T)
    }
    if (cached.staleUntil > now) {
      entries.delete(key)
      entries.set(key, cached)
      const record = getOrStartInflight(key, userId, logicalKey, ttlMs, SWR_STALE_WINDOW_MS, loader, true)
      void (record.promise as Promise<T>).then(
        (fresh) => {
          if (record.invalidated || record.epoch !== globalEpoch) return
          if (!onBackgroundUpdate) return
          try {
            onBackgroundUpdate(fresh)
          } catch {
            // Observer failures must not surface as unhandled background rejections.
          }
        },
        (error) => {
          // Only access denials evict stale entries; transient network errors retain them until expiry.
          if (
            accessDenied(error) &&
            !record.invalidated &&
            record.epoch === globalEpoch &&
            entries.get(key) === cached
          ) {
            entries.delete(key)
          }
        },
      )
      return Promise.resolve(cached.value as T)
    }
    entries.delete(key)
  }

  const record = getOrStartInflight(key, userId, logicalKey, ttlMs, SWR_STALE_WINDOW_MS, loader)
  return attachWaiter<T>(key, record, callerSignal)
}

export function invalidateQueryCache(prefix?: string): void {
  for (const [cacheKey, entry] of entries) {
    if (!prefix || entry.key.startsWith(prefix) || cacheKey.startsWith(prefix)) {
      entries.delete(cacheKey)
    }
  }
  for (const [cacheKey, record] of inflight) {
    if (!prefix || record.key.startsWith(prefix) || cacheKey.startsWith(prefix)) {
      record.invalidated = true
      inflight.delete(cacheKey)
    }
  }
}

/**
 * Invalidate domain caches across direct keys, `sr:` (useScopedRead) keys, and `cq:` (useCourseQuery) keys.
 */
export function invalidateDomainCache(...prefixes: string[]): void {
  if (!prefixes.length) {
    invalidateQueryCache()
    return
  }
  const matches = (key: string) =>
    prefixes.some((prefix) => {
      if (!prefix) return true
      const normalized = prefix === 'dashboard' ? 'dashboard:' : prefix
      return (
        key.startsWith(prefix) ||
        key.startsWith(normalized) ||
        key.startsWith(`sr:${prefix}`) ||
        key.startsWith(`sr:${normalized}`) ||
        (key.startsWith('cq:') && key.includes(`:${prefix}`))
      )
    })
  for (const [cacheKey, entry] of entries) {
    if (matches(entry.key) || matches(cacheKey)) {
      entries.delete(cacheKey)
    }
  }
  for (const [cacheKey, record] of inflight) {
    if (matches(record.key) || matches(cacheKey)) {
      record.invalidated = true
      inflight.delete(cacheKey)
    }
  }
  for (const hook of invalidateDomainHooks) {
    try {
      hook(prefixes)
    } catch {
      // Listener errors must not block cache invalidation.
    }
  }
}

export function invalidateQueryCacheForUser(userId: string, prefix?: string): void {
  for (const [cacheKey, entry] of entries) {
    if (entry.userId === userId && (!prefix || entry.key.startsWith(prefix))) {
      entries.delete(cacheKey)
    }
  }
  for (const [cacheKey, record] of inflight) {
    if (record.userId === userId && (!prefix || record.key.startsWith(prefix))) {
      record.invalidated = true
      inflight.delete(cacheKey)
    }
  }
}

export function clearQueryCache(): void {
  globalEpoch++
  entries.clear()
  const active = [...inflight.values()]
  inflight.clear()
  for (const record of active) {
    record.invalidated = true
    record.controller.abort(new DOMException('Cache cleared', 'AbortError'))
  }
  for (const hook of clearHooks) {
    try {
      hook()
    } catch {
      // Listener errors must not block cache clearing.
    }
  }
}

export function queryCacheStats(): { entries: number; inflight: number } {
  const now = Date.now()
  for (const [cacheKey, entry] of entries) {
    if (entry.staleUntil <= now) {
      entries.delete(cacheKey)
    }
  }
  return { entries: entries.size, inflight: inflight.size }
}
