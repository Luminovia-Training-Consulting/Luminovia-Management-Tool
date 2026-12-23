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
}

interface InflightEntry {
  userId: string
  key: string
  epoch: number
  invalidated: boolean
  controller: AbortController
  waiters: number
  settled: boolean
  promise: Promise<unknown>
}

const MAX_ENTRIES = 120

const entries = new Map<string, CacheEntry>()
const inflight = new Map<string, InflightEntry>()
let globalEpoch = 0

function makeCacheKey(userId: string, key: string): string {
  return `${userId.length}:${userId}::${key}`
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
      if (record.waiters === 0 && !record.settled) {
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

  let record = inflight.get(cacheKey)
  if (!record) {
    const controller = new AbortController()
    const created: InflightEntry = {
      userId: options.userId,
      key: options.key,
      epoch: globalEpoch,
      invalidated: false,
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
          options.ttlMs > 0
        ) {
          setCacheEntry(cacheKey, {
            userId: options.userId,
            key: options.key,
            value,
            expiresAt: Date.now() + options.ttlMs,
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

    record = created
  }

  return attachWaiter<T>(cacheKey, record, options.signal)
}

export function invalidateQueryCache(prefix?: string): void {
  for (const [cacheKey, entry] of entries) {
    if (!prefix || entry.key.startsWith(prefix)) {
      entries.delete(cacheKey)
    }
  }
  for (const [cacheKey, record] of inflight) {
    if (!prefix || record.key.startsWith(prefix)) {
      record.invalidated = true
      inflight.delete(cacheKey)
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
}

export function queryCacheStats(): { entries: number; inflight: number } {
  const now = Date.now()
  for (const [cacheKey, entry] of entries) {
    if (entry.expiresAt <= now) {
      entries.delete(cacheKey)
    }
  }
  return { entries: entries.size, inflight: inflight.size }
}
