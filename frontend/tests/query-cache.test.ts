import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  SWR_STALE_WINDOW_MS,
  cachedRead,
  clearQueryCache,
  hashReader,
  invalidateQueryCache,
  invalidateQueryCacheForUser,
  peekCached,
  queryCacheStats,
  scopedCacheKey,
  swrRead,
} from '../app/lib/query-cache'

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

afterEach(() => {
  clearQueryCache()
  vi.useRealTimers()
})

describe('query-cache', () => {
  it('deduplicates concurrent in-flight reads and serves subsequent reads from cache', async () => {
    const pending = deferred<string>()
    const loader = vi.fn(() => pending.promise)

    const p1 = cachedRead({ userId: 'u1', key: 'venues:1', ttlMs: 10_000 }, loader)
    const p2 = cachedRead({ userId: 'u1', key: 'venues:1', ttlMs: 10_000 }, loader)

    expect(loader).toHaveBeenCalledTimes(1)
    expect(queryCacheStats()).toEqual({ entries: 0, inflight: 1 })

    pending.resolve('ok')
    expect(await Promise.all([p1, p2])).toEqual(['ok', 'ok'])
    expect(queryCacheStats()).toEqual({ entries: 1, inflight: 0 })

    const p3 = await cachedRead({ userId: 'u1', key: 'venues:1', ttlMs: 10_000 }, loader)
    expect(p3).toBe('ok')
    expect(loader).toHaveBeenCalledTimes(1)
  })

  it('rejects an already-aborted signal without starting the loader or joining in-flight', async () => {
    const loader = vi.fn().mockResolvedValue('never')
    const controller = new AbortController()
    controller.abort(new Error('already cancelled'))

    await expect(
      cachedRead({ userId: 'u1', key: 'k', ttlMs: 10_000, signal: controller.signal }, loader),
    ).rejects.toThrow('already cancelled')
    expect(loader).not.toHaveBeenCalled()
    expect(queryCacheStats()).toEqual({ entries: 0, inflight: 0 })
  })

  it('handles caller-local abort without canceling sibling waiters', async () => {
    const pending = deferred<string>()
    let loaderSignal: AbortSignal | undefined
    const loader = vi.fn((signal: AbortSignal) => {
      loaderSignal = signal
      return pending.promise
    })

    const c1 = new AbortController()
    const c2 = new AbortController()

    const p1 = cachedRead({ userId: 'u1', key: 'shared', ttlMs: 10_000, signal: c1.signal }, loader)
    const p2 = cachedRead({ userId: 'u1', key: 'shared', ttlMs: 10_000, signal: c2.signal }, loader)

    c1.abort(new Error('first cancelled'))
    await expect(p1).rejects.toThrow('first cancelled')
    expect(loaderSignal?.aborted).toBe(false)

    pending.resolve('still-alive')
    expect(await p2).toBe('still-alive')
    expect(queryCacheStats()).toEqual({ entries: 1, inflight: 0 })
  })

  it('aborts the underlying loader signal only when all waiters abort', async () => {
    const pending = deferred<string>()
    let loaderSignal: AbortSignal | undefined
    const loader = vi.fn((signal: AbortSignal) => {
      loaderSignal = signal
      signal.addEventListener('abort', () => pending.reject(signal.reason), { once: true })
      return pending.promise
    })

    const c1 = new AbortController()
    const c2 = new AbortController()

    const p1 = cachedRead({ userId: 'u1', key: 'shared', ttlMs: 10_000, signal: c1.signal }, loader)
    const p2 = cachedRead({ userId: 'u1', key: 'shared', ttlMs: 10_000, signal: c2.signal }, loader)

    c1.abort(new Error('w1'))
    await expect(p1).rejects.toThrow('w1')
    expect(loaderSignal?.aborted).toBe(false)

    c2.abort(new Error('w2'))
    await expect(p2).rejects.toThrow('w2')
    expect(loaderSignal?.aborted).toBe(true)
    expect(queryCacheStats()).toEqual({ entries: 0, inflight: 0 })
  })

  it('does not cache rejected loaders and retries on the next call', async () => {
    const loader = vi
      .fn<() => Promise<string>>()
      .mockRejectedValueOnce(new Error('boom'))
      .mockResolvedValueOnce('recovered')

    await expect(cachedRead({ userId: 'u1', key: 'flaky', ttlMs: 10_000 }, loader)).rejects.toThrow('boom')
    expect(queryCacheStats()).toEqual({ entries: 0, inflight: 0 })

    expect(await cachedRead({ userId: 'u1', key: 'flaky', ttlMs: 10_000 }, loader)).toBe('recovered')
    expect(loader).toHaveBeenCalledTimes(2)
    expect(queryCacheStats()).toEqual({ entries: 1, inflight: 0 })
  })

  it('isolates cache entries by actor and prevents cleared in-flight responses from repopulating cache', async () => {
    const loaderA = vi.fn().mockResolvedValue('secret-a')
    const loaderB = vi.fn().mockResolvedValue('secret-b')

    expect(await cachedRead({ userId: 'a', key: 'item', ttlMs: 10_000 }, loaderA)).toBe('secret-a')
    expect(await cachedRead({ userId: 'b', key: 'item', ttlMs: 10_000 }, loaderB)).toBe('secret-b')
    expect(loaderA).toHaveBeenCalledTimes(1)
    expect(loaderB).toHaveBeenCalledTimes(1)
    expect(queryCacheStats()).toEqual({ entries: 2, inflight: 0 })

    // In-flight loader that ignores AbortSignal must NOT repopulate after clearQueryCache().
    const stubborn = deferred<string>()
    let stubbornSignal: AbortSignal | undefined
    const inflightPromise = cachedRead({ userId: 'a', key: 'late', ttlMs: 10_000 }, (signal) => {
      stubbornSignal = signal
      return stubborn.promise
    })
    clearQueryCache()
    expect(stubbornSignal?.aborted).toBe(true)
    expect(queryCacheStats()).toEqual({ entries: 0, inflight: 0 })

    stubborn.resolve('stale-data')
    await inflightPromise
    expect(queryCacheStats()).toEqual({ entries: 0, inflight: 0 })

    const freshLoader = vi.fn().mockResolvedValue('fresh-data')
    expect(await cachedRead({ userId: 'a', key: 'late', ttlMs: 10_000 }, freshLoader)).toBe('fresh-data')
    expect(freshLoader).toHaveBeenCalledTimes(1)
  })

  it('supports prefix invalidation globally and per user', async () => {
    await cachedRead({ userId: 'u1', key: 'venues:1', ttlMs: 10_000 }, async () => 'v1')
    await cachedRead({ userId: 'u1', key: 'taxonomy:1', ttlMs: 10_000 }, async () => 't1')
    await cachedRead({ userId: 'u2', key: 'venues:1', ttlMs: 10_000 }, async () => 'v2')
    await cachedRead({ userId: 'u2', key: 'taxonomy:1', ttlMs: 10_000 }, async () => 't2')
    expect(queryCacheStats()).toEqual({ entries: 4, inflight: 0 })

    invalidateQueryCacheForUser('u1', 'venues:')
    expect(queryCacheStats()).toEqual({ entries: 3, inflight: 0 })

    const u1Venues = vi.fn().mockResolvedValue('v1-new')
    const u2Venues = vi.fn().mockResolvedValue('v2-cached')
    expect(await cachedRead({ userId: 'u1', key: 'venues:1', ttlMs: 10_000 }, u1Venues)).toBe('v1-new')
    expect(await cachedRead({ userId: 'u2', key: 'venues:1', ttlMs: 10_000 }, u2Venues)).toBe('v2')
    expect(u1Venues).toHaveBeenCalledTimes(1)
    expect(u2Venues).toHaveBeenCalledTimes(0)

    invalidateQueryCache('taxonomy:')
    expect(queryCacheStats()).toEqual({ entries: 2, inflight: 0 })

    const u1Tax = vi.fn().mockResolvedValue('t1-new')
    expect(await cachedRead({ userId: 'u1', key: 'taxonomy:1', ttlMs: 10_000 }, u1Tax)).toBe('t1-new')
    expect(u1Tax).toHaveBeenCalledTimes(1)
  })

  it('does not let an earlier in-flight call overwrite a forced refresh', async () => {
    const first = deferred<string>()
    const second = deferred<string>()

    const p1 = cachedRead({ userId: 'u1', key: 'k', ttlMs: 10_000 }, () => first.promise)
    const p2 = cachedRead({ userId: 'u1', key: 'k', ttlMs: 10_000, force: true }, () => second.promise)

    second.resolve('fresh')
    expect(await p2).toBe('fresh')

    first.resolve('stale')
    expect(await p1).toBe('stale')

    const thirdLoader = vi.fn().mockResolvedValue('should-not-run')
    expect(await cachedRead({ userId: 'u1', key: 'k', ttlMs: 10_000 }, thirdLoader)).toBe('fresh')
    expect(thirdLoader).not.toHaveBeenCalled()
  })

  it('expires entries after ttlMs', async () => {
    vi.useFakeTimers()
    const loader = vi
      .fn<() => Promise<string>>()
      .mockResolvedValueOnce('first')
      .mockResolvedValueOnce('second')

    expect(await cachedRead({ userId: 'u1', key: 'ttl', ttlMs: 5_000 }, loader)).toBe('first')
    vi.advanceTimersByTime(4_999)
    expect(await cachedRead({ userId: 'u1', key: 'ttl', ttlMs: 5_000 }, loader)).toBe('first')
    expect(loader).toHaveBeenCalledTimes(1)

    vi.advanceTimersByTime(2)
    expect(queryCacheStats()).toEqual({ entries: 0, inflight: 0 })
    expect(await cachedRead({ userId: 'u1', key: 'ttl', ttlMs: 5_000 }, loader)).toBe('second')
    expect(loader).toHaveBeenCalledTimes(2)
  })

  it('evicts the least recently used entry when exceeding 120 entries', async () => {
    for (let i = 0; i < 120; i++) {
      await cachedRead({ userId: 'u1', key: `k:${i}`, ttlMs: 60_000 }, async () => i)
    }
    expect(queryCacheStats()).toEqual({ entries: 120, inflight: 0 })

    // Touch k:0 so k:1 becomes the oldest entry.
    const hit0 = vi.fn().mockResolvedValue(999)
    expect(await cachedRead({ userId: 'u1', key: 'k:0', ttlMs: 60_000 }, hit0)).toBe(0)
    expect(hit0).not.toHaveBeenCalled()

    await cachedRead({ userId: 'u1', key: 'k:120', ttlMs: 60_000 }, async () => 120)
    expect(queryCacheStats()).toEqual({ entries: 120, inflight: 0 })

    const reload0 = vi.fn().mockResolvedValue(1000)
    const reload1 = vi.fn().mockResolvedValue(1001)
    expect(await cachedRead({ userId: 'u1', key: 'k:0', ttlMs: 60_000 }, reload0)).toBe(0)
    expect(reload0).not.toHaveBeenCalled()
    expect(await cachedRead({ userId: 'u1', key: 'k:1', ttlMs: 60_000 }, reload1)).toBe(1001)
    expect(reload1).toHaveBeenCalledTimes(1)
  })

  it('serves stale SWR values immediately within the 5-minute window and revalidates in background', async () => {
    vi.useFakeTimers()
    const key = scopedCacheKey('u1', 'dashboard:summary')
    expect(peekCached(key)).toBeUndefined()

    const bg = deferred<string>()
    const loader = vi
      .fn<() => Promise<string>>()
      .mockResolvedValueOnce('v1')
      .mockImplementationOnce(() => bg.promise)
      .mockResolvedValueOnce('v3')

    expect(await swrRead(key, 1_000, loader)).toBe('v1')
    expect(peekCached(key)).toBe('v1')
    expect(loader).toHaveBeenCalledTimes(1)

    // Still fresh before TTL expires.
    vi.advanceTimersByTime(500)
    expect(await swrRead(key, 1_000, loader)).toBe('v1')
    expect(loader).toHaveBeenCalledTimes(1)

    // Enter stale window: return stale immediately and deduplicate background revalidation.
    vi.advanceTimersByTime(600)
    const onUpdate1 = vi.fn()
    const onUpdate2 = vi.fn()
    expect(await swrRead(key, 1_000, loader, onUpdate1)).toBe('v1')
    expect(await swrRead(key, 1_000, loader, onUpdate2)).toBe('v1')
    expect(loader).toHaveBeenCalledTimes(2)

    bg.resolve('v2')
    for (let i = 0; i < 6; i++) await Promise.resolve()
    expect(onUpdate1).toHaveBeenCalledWith('v2')
    expect(onUpdate2).toHaveBeenCalledWith('v2')
    expect(peekCached(key)).toBe('v2')

    // Past TTL + 5-minute stale window, entry expires completely.
    vi.advanceTimersByTime(1_000 + SWR_STALE_WINDOW_MS + 1)
    expect(peekCached(key)).toBeUndefined()
    expect(await swrRead(key, 1_000, loader)).toBe('v3')
    expect(loader).toHaveBeenCalledTimes(3)
  })

  it('never caches SWR rejections and keeps prior stale entry on background failure', async () => {
    vi.useFakeTimers()
    const missKey = scopedCacheKey('u1', 'flaky-swr')
    const failLoader = vi
      .fn<() => Promise<string>>()
      .mockRejectedValueOnce(new Error('transient'))
      .mockResolvedValueOnce('ok')

    await expect(swrRead(missKey, 5_000, failLoader)).rejects.toThrow('transient')
    expect(peekCached(missKey)).toBeUndefined()
    expect(await swrRead(missKey, 5_000, failLoader)).toBe('ok')
    expect(failLoader).toHaveBeenCalledTimes(2)

    // Background failure keeps prior valid stale value without throwing or calling callback.
    vi.advanceTimersByTime(5_500)
    const onUpdate = vi.fn()
    const bgFail = vi.fn().mockRejectedValueOnce(new Error('offline'))
    expect(await swrRead(missKey, 5_000, bgFail, onUpdate)).toBe('ok')
    for (let i = 0; i < 6; i++) await Promise.resolve()
    expect(onUpdate).not.toHaveBeenCalled()
    expect(peekCached(missKey)).toBe('ok')
  })

  it('prevents background SWR callbacks after clearQueryCache and supports user invalidation', async () => {
    vi.useFakeTimers()
    const u1Key = scopedCacheKey('u1', 'dash:a')
    const u2Key = scopedCacheKey('u2', 'dash:a')
    await swrRead(u1Key, 1_000, async () => 'a1')
    await swrRead(u2Key, 1_000, async () => 'a2')

    invalidateQueryCacheForUser('u1', 'dash:')
    expect(peekCached(u1Key)).toBeUndefined()
    expect(peekCached(u2Key)).toBe('a2')

    vi.advanceTimersByTime(1_500)
    const staleBg = deferred<string>()
    const onUpdate = vi.fn()
    expect(await swrRead(u2Key, 1_000, () => staleBg.promise, onUpdate)).toBe('a2')
    clearQueryCache()
    staleBg.resolve('leaked')
    for (let i = 0; i < 6; i++) await Promise.resolve()
    expect(onUpdate).not.toHaveBeenCalled()
    expect(peekCached(u2Key)).toBeUndefined()
  })

  it('computes deterministic FNV-1a hashes via shared hashReader', () => {
    function readAlpha() {
      return 'alpha'
    }
    function readBeta() {
      return 'alpha'
    }
    function expectedFnv1a(fn: (...args: never[]) => unknown): string {
      const source = `${fn.name}:${Function.prototype.toString.call(fn)}`
      let hash = 0x811c9dc5
      for (let i = 0; i < source.length; i++) {
        hash ^= source.charCodeAt(i)
        hash = Math.imul(hash, 0x01000193)
      }
      return (hash >>> 0).toString(16)
    }

    const alphaHash = hashReader(readAlpha)
    expect(alphaHash).toMatch(/^[0-9a-f]+$/)
    expect(alphaHash).toBe(hashReader(readAlpha))
    expect(alphaHash).toBe(expectedFnv1a(readAlpha))
    expect(alphaHash).not.toBe(hashReader(readBeta))

    const anonA = () => 1
    const anonB = () => 2
    expect(hashReader(anonA)).toBe(expectedFnv1a(anonA))
    expect(hashReader(anonA)).not.toBe(hashReader(anonB))
  })
})
