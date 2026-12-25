// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, ref } from 'vue'
import { z } from 'zod'
import { useCourseQuery } from '../app/composables/useCourseQuery'
import { usePortalMutation, usePortalQuery } from '../app/composables/usePortalQuery'
import { useScopedRead } from '../app/composables/useScopedRead'
import {
  SWR_STALE_WINDOW_MS,
  clearPortalQueries,
  fetchPortalQuery,
  invalidateDomainQueries,
  peekPortalQuery,
  portalDomainKey,
  portalQueryCacheStats,
  portalQueryClient,
  portalQueryKey,
  registerPortalCacheClearHook,
  registerPortalDomainInvalidationHook,
  shouldRetryPortalQuery,
  swrPortalQuery,
} from '../app/lib/query-client'
import type { ScopedRpc } from '../app/lib/scoped-rpc'

const mocks = vi.hoisted(() => ({
  sessionRef: null as unknown,
  permissionsRef: null as unknown,
  portalClient: {} as SupabaseClient,
}))

vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: mocks.sessionRef,
    permissions: mocks.permissionsRef,
  }),
}))

vi.mock('~/composables/usePortal', () => ({
  usePortal: () => mocks.portalClient,
}))

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

function createSpyStorage() {
  const data = new Map<string, string>()
  const setItem = vi.fn((key: string, value: string) => {
    data.set(key, value)
  })
  const storage: Storage = {
    get length() {
      return data.size
    },
    clear() {
      data.clear()
    },
    getItem(key: string) {
      return data.get(key) ?? null
    },
    key(index: number) {
      return [...data.keys()][index] ?? null
    },
    removeItem(key: string) {
      data.delete(key)
    },
    setItem,
  }
  return { storage, setItem, data }
}

const sampleSession = {
  user: { id: 'actor-1' },
  access_token: 'tok-vue-query',
} as Session

describe('vue-query client and composables', () => {
  let localStore: ReturnType<typeof createSpyStorage>
  let sessionStore: ReturnType<typeof createSpyStorage>
  let originalLocalStorage: PropertyDescriptor | undefined
  let originalSessionStorage: PropertyDescriptor | undefined
  const mounted: Array<{ unmount: () => void }> = []

  function track<T extends { unmount: () => void }>(wrapper: T): T {
    mounted.push(wrapper)
    return wrapper
  }

  beforeEach(() => {
    vi.clearAllMocks()
    clearPortalQueries()
    mocks.sessionRef = ref<Session | null>(sampleSession)
    mocks.permissionsRef = ref<string[]>(['jobs.read', 'courses.read'])
    mocks.portalClient = {
      auth: { getSession: vi.fn().mockResolvedValue({ data: { session: sampleSession } }) },
    } as unknown as SupabaseClient

    originalLocalStorage = Object.getOwnPropertyDescriptor(window, 'localStorage')
    originalSessionStorage = Object.getOwnPropertyDescriptor(window, 'sessionStorage')
    localStore = createSpyStorage()
    sessionStore = createSpyStorage()
    Object.defineProperty(window, 'localStorage', { value: localStore.storage, configurable: true })
    Object.defineProperty(window, 'sessionStorage', { value: sessionStore.storage, configurable: true })
  })

  afterEach(() => {
    while (mounted.length) mounted.pop()?.unmount()
    clearPortalQueries()
    expect(localStore.setItem).not.toHaveBeenCalled()
    expect(sessionStore.setItem).not.toHaveBeenCalled()
    if (originalLocalStorage) {
      Object.defineProperty(window, 'localStorage', originalLocalStorage)
    }
    if (originalSessionStorage) {
      Object.defineProperty(window, 'sessionStorage', originalSessionStorage)
    }
    vi.useRealTimers()
  })

  it('retries only 429/502/503/504 up to 2 retries and never retries client errors, denials, Zod, or aborts', () => {
    for (const status of [429, 502, 503, 504]) {
      expect(shouldRetryPortalQuery(0, { status })).toBe(true)
      expect(shouldRetryPortalQuery(1, { status })).toBe(true)
      expect(shouldRetryPortalQuery(2, { status })).toBe(false)
      expect(shouldRetryPortalQuery(3, { status })).toBe(false)
    }

    expect(shouldRetryPortalQuery(0, { statusCode: 503 })).toBe(true)
    expect(shouldRetryPortalQuery(0, { status: '429' })).toBe(true)
    expect(shouldRetryPortalQuery(0, { context: { status: 502 } })).toBe(true)
    expect(shouldRetryPortalQuery(0, { code: 'PT504' })).toBe(true)

    for (const status of [400, 401, 403, 404, 409, 422, 500]) {
      expect(shouldRetryPortalQuery(0, { status })).toBe(false)
    }

    expect(shouldRetryPortalQuery(0, new Error('no status'))).toBe(false)
    expect(shouldRetryPortalQuery(0, { code: '42501', status: 503 })).toBe(false)
    expect(shouldRetryPortalQuery(0, { code: 'PT403' })).toBe(false)
    expect(shouldRetryPortalQuery(0, new Error('denied'))).toBe(false)
    expect(shouldRetryPortalQuery(0, new Error('session_changed'))).toBe(false)

    const parsed = z.string().safeParse(42)
    expect(parsed.success).toBe(false)
    if (!parsed.success) {
      expect(shouldRetryPortalQuery(0, parsed.error)).toBe(false)
    }
    expect(shouldRetryPortalQuery(0, { name: 'ZodError', status: 503 })).toBe(false)
    expect(shouldRetryPortalQuery(0, new DOMException('cancelled', 'AbortError'))).toBe(false)
    expect(shouldRetryPortalQuery(0, { name: 'AbortError', status: 503 })).toBe(false)
  })

  it('builds collision-free structured portalQueryKey and portalDomainKey tuples including colons in userId', async () => {
    const keyA = portalQueryKey('user:1', 'perm:a', 'items:list', '42')
    const keyB = portalQueryKey('user:1:perm:a', '', 'items:list', '42')
    expect(keyA).toEqual(['portal', 'user:1', 'perm:a', 'items:list', '42'])
    expect(keyB).toEqual(['portal', 'user:1:perm:a', '', 'items:list', '42'])

    const domainA = portalDomainKey('user:1', 'a:b')
    const domainB = portalDomainKey('user:1:a', 'b')
    expect(domainA).toEqual(['portal', 'user:1', '', 'a:b'])
    expect(domainB).toEqual(['portal', 'user:1:a', '', 'b'])

    await fetchPortalQuery({ userId: 'user:1', key: 'a:b', ttlMs: 10_000 }, async () => 'secret-1')
    await fetchPortalQuery({ userId: 'user:1:a', key: 'b', ttlMs: 10_000 }, async () => 'secret-2')
    expect(peekPortalQuery<string>(domainA)).toBe('secret-1')
    expect(peekPortalQuery<string>(domainB)).toBe('secret-2')

    const permA = await fetchPortalQuery(
      { userId: 'user:1', permKey: 'read', key: 'doc', ttlMs: 10_000 },
      async () => 'read-only',
    )
    const permB = await fetchPortalQuery(
      { userId: 'user:1', permKey: 'write', key: 'doc', ttlMs: 10_000 },
      async () => 'read-write',
    )
    expect(permA).toBe('read-only')
    expect(permB).toBe('read-write')
    expect(peekPortalQuery<string>(portalQueryKey('user:1', 'read', 'doc'))).toBe('read-only')
    expect(peekPortalQuery<string>(portalQueryKey('user:1', 'write', 'doc'))).toBe('read-write')
  })

  it('deduplicates fetchPortalQuery, honors TTL and force, and detaches caller AbortSignal', async () => {
    const pending = deferred<string>()
    let loaderSignal: AbortSignal | undefined
    const loader = vi.fn((signal: AbortSignal) => {
      loaderSignal = signal
      return pending.promise
    })

    const c1 = new AbortController()
    const c2 = new AbortController()
    const p1 = fetchPortalQuery({ userId: 'u1', key: 'venues:1', ttlMs: 5_000, signal: c1.signal }, loader)
    const p2 = fetchPortalQuery({ userId: 'u1', key: 'venues:1', ttlMs: 5_000, signal: c2.signal }, loader)

    expect(loader).toHaveBeenCalledTimes(1)
    expect(portalQueryCacheStats()).toEqual({ entries: 0, inflight: 1 })

    c1.abort(new Error('first cancelled'))
    await expect(p1).rejects.toThrow('first cancelled')
    expect(loaderSignal?.aborted).toBe(false)

    pending.resolve('venue-ok')
    expect(await p2).toBe('venue-ok')
    expect(portalQueryCacheStats()).toEqual({ entries: 1, inflight: 0 })

    const abortedController = new AbortController()
    abortedController.abort(new Error('pre-aborted'))
    const skippedLoader = vi.fn().mockResolvedValue('never')
    await expect(
      fetchPortalQuery(
        { userId: 'u1', key: 'pre', ttlMs: 5_000, signal: abortedController.signal },
        skippedLoader,
      ),
    ).rejects.toThrow('pre-aborted')
    expect(skippedLoader).not.toHaveBeenCalled()

    const forcedLoader = vi.fn().mockResolvedValue('venue-fresh')
    expect(
      await fetchPortalQuery({ userId: 'u1', key: 'venues:1', ttlMs: 5_000, force: true }, forcedLoader),
    ).toBe('venue-fresh')
    expect(forcedLoader).toHaveBeenCalledTimes(1)
  })

  it('expires fetchPortalQuery entries after TTL and evicts on accessDenied or clearPortalQueries', async () => {
    vi.useFakeTimers()
    const key = portalDomainKey('u1', 'ttl:item')
    const loader = vi
      .fn<() => Promise<string>>()
      .mockResolvedValueOnce('first')
      .mockResolvedValueOnce('second')

    expect(await fetchPortalQuery({ userId: 'u1', key: 'ttl:item', ttlMs: 2_000 }, loader)).toBe('first')
    vi.advanceTimersByTime(1_999)
    expect(await fetchPortalQuery({ userId: 'u1', key: 'ttl:item', ttlMs: 2_000 }, loader)).toBe('first')
    expect(loader).toHaveBeenCalledTimes(1)

    vi.advanceTimersByTime(2)
    expect(await fetchPortalQuery({ userId: 'u1', key: 'ttl:item', ttlMs: 2_000 }, loader)).toBe('second')
    expect(loader).toHaveBeenCalledTimes(2)
    expect(peekPortalQuery<string>(key)).toBe('second')

    await expect(
      fetchPortalQuery({ userId: 'u1', key: 'ttl:item', ttlMs: 2_000, force: true }, async () => {
        throw Object.assign(new Error('forbidden'), { code: '42501', status: 403 })
      }),
    ).rejects.toThrow('forbidden')
    expect(peekPortalQuery<string>(key)).toBeUndefined()

    const late = deferred<string>()
    let lateSignal: AbortSignal | undefined
    const inflight = fetchPortalQuery({ userId: 'u1', key: 'late:item', ttlMs: 10_000 }, (signal) => {
      lateSignal = signal
      return late.promise
    })
    clearPortalQueries()
    expect(lateSignal?.aborted).toBe(true)
    late.resolve('stale-after-clear')
    const settledError = await inflight.catch((err: unknown) => err)
    expect(settledError).toBeInstanceOf(Error)
    expect(
      (settledError as Error).name === 'AbortError' || (settledError as Error).message === 'CancelledError',
    ).toBe(true)
    expect(peekPortalQuery<string>(portalDomainKey('u1', 'late:item'))).toBeUndefined()
    expect(portalQueryCacheStats()).toEqual({ entries: 0, inflight: 0 })

    const freshAfterClear = vi.fn().mockResolvedValue('fresh-after-clear')
    expect(await fetchPortalQuery({ userId: 'u1', key: 'late:item', ttlMs: 10_000 }, freshAfterClear)).toBe(
      'fresh-after-clear',
    )
    expect(freshAfterClear).toHaveBeenCalledTimes(1)
  })

  it('serves swrPortalQuery fresh hits, revalidates stale hits, evicts on accessDenied, and retains on transient errors', async () => {
    vi.useFakeTimers()
    const key = portalDomainKey('u1', 'dashboard:summary')
    const bg = deferred<string>()
    const loader = vi
      .fn<() => Promise<string>>()
      .mockResolvedValueOnce('v1')
      .mockImplementationOnce(() => bg.promise)
      .mockResolvedValueOnce('v3')

    expect(await swrPortalQuery(key, 1_000, loader)).toBe('v1')
    expect(peekPortalQuery<string>(key)).toBe('v1')
    expect(loader).toHaveBeenCalledTimes(1)

    vi.advanceTimersByTime(500)
    expect(await swrPortalQuery(key, 1_000, loader)).toBe('v1')
    expect(loader).toHaveBeenCalledTimes(1)

    vi.advanceTimersByTime(600)
    const onUpdate1 = vi.fn()
    const onUpdate2 = vi.fn()
    expect(await swrPortalQuery(key, 1_000, loader, onUpdate1)).toBe('v1')
    expect(await swrPortalQuery(key, 1_000, loader, onUpdate2)).toBe('v1')
    expect(loader).toHaveBeenCalledTimes(2)

    bg.resolve('v2')
    for (let i = 0; i < 8; i++) await Promise.resolve()
    expect(onUpdate1).toHaveBeenCalledWith('v2')
    expect(onUpdate2).toHaveBeenCalledWith('v2')
    expect(peekPortalQuery<string>(key)).toBe('v2')

    // Transient failure during stale revalidation retains cached value.
    vi.advanceTimersByTime(1_500)
    const onTransient = vi.fn()
    expect(
      await swrPortalQuery(
        key,
        1_000,
        async () => {
          throw Object.assign(new Error('offline'), { status: 503 })
        },
        onTransient,
      ),
    ).toBe('v2')
    for (let i = 0; i < 8; i++) await Promise.resolve()
    expect(onTransient).not.toHaveBeenCalled()
    expect(peekPortalQuery<string>(key)).toBe('v2')

    // Access denial during stale revalidation evicts cached value.
    const onDenied = vi.fn()
    expect(
      await swrPortalQuery(
        key,
        1_000,
        async () => {
          throw Object.assign(new Error('denied'), { code: '42501', status: 403 })
        },
        onDenied,
      ),
    ).toBe('v2')
    for (let i = 0; i < 8; i++) await Promise.resolve()
    expect(onDenied).not.toHaveBeenCalled()
    expect(peekPortalQuery<string>(key)).toBeUndefined()

    // Full expiry past TTL + SWR window misses and reloads.
    expect(await swrPortalQuery(key, 1_000, loader)).toBe('v3')
    vi.advanceTimersByTime(1_000 + SWR_STALE_WINDOW_MS + 1)
    expect(peekPortalQuery<string>(key)).toBeUndefined()
  })

  it('invalidates direct, sr:, and cq: keys via invalidateDomainQueries and fires clear/invalidation hooks', async () => {
    const directKey = portalDomainKey('u1', 'finance:summary')
    const srKey = portalQueryKey('u1', 'finance.read', 'sr:finance:list', 'page-1')
    const cqKey = portalQueryKey('u1', 'courses.read', 'cq:template:finance', 'tpl-1')
    const unrelatedKey = portalDomainKey('u1', 'taxonomy:topics')

    await swrPortalQuery(directKey, 10_000, async () => 'direct')
    await swrPortalQuery(srKey, 10_000, async () => 'scoped')
    await swrPortalQuery(cqKey, 10_000, async () => 'course')
    await swrPortalQuery(unrelatedKey, 10_000, async () => 'keep')

    const onInvalidate = vi.fn()
    const onClear = vi.fn()
    const offInvalidate = registerPortalDomainInvalidationHook(onInvalidate)
    const offClear = registerPortalCacheClearHook(onClear)

    invalidateDomainQueries('finance')
    expect(onInvalidate).toHaveBeenCalledWith(['finance'])
    expect(peekPortalQuery<string>(directKey)).toBeUndefined()
    expect(peekPortalQuery<string>(srKey)).toBeUndefined()
    expect(peekPortalQuery<string>(cqKey)).toBeUndefined()
    expect(peekPortalQuery<string>(unrelatedKey)).toBe('keep')

    clearPortalQueries()
    expect(onClear).toHaveBeenCalledTimes(1)
    expect(peekPortalQuery<string>(unrelatedKey)).toBeUndefined()
    expect(portalQueryCacheStats()).toEqual({ entries: 0, inflight: 0 })

    offInvalidate()
    offClear()
    invalidateDomainQueries('finance')
    clearPortalQueries()
    expect(onInvalidate).toHaveBeenCalledTimes(1)
    expect(onClear).toHaveBeenCalledTimes(1)
  })

  it('runs usePortalQuery and usePortalMutation without VueQueryPlugin using structured keys and AbortSignal', async () => {
    let seenSignal: AbortSignal | undefined
    const queryFn = vi.fn(async (signal: AbortSignal) => {
      seenSignal = signal
      return { ok: true }
    })
    const mutationFn = vi.fn(async (label: string) => `saved:${label}`)

    let queryResult!: ReturnType<typeof usePortalQuery<{ ok: boolean }>>
    let mutationResult!: ReturnType<typeof usePortalMutation<string, unknown, string>>

    const Harness = defineComponent({
      setup() {
        queryResult = usePortalQuery({
          key: ['items', 'list'],
          queryFn,
        })
        mutationResult = usePortalMutation({ mutationFn })
        return () => null
      },
    })

    track(mount(Harness))
    await flushPromises()

    expect(queryFn).toHaveBeenCalledTimes(1)
    expect(seenSignal).toBeInstanceOf(AbortSignal)
    expect(queryResult.data.value).toEqual({ ok: true })

    const keys = portalQueryClient
      .getQueryCache()
      .getAll()
      .map((q) => q.queryKey)
    expect(keys).toEqual([['portal', 'actor-1', 'jobs.read,courses.read', 'items', 'list']])

    expect(await mutationResult.mutateAsync('alpha')).toBe('saved:alpha')
    expect(mutationFn).toHaveBeenCalledTimes(1)
    expect(mutationFn.mock.calls[0]?.[0]).toBe('alpha')
    expect(mutationResult.data.value).toBe('saved:alpha')

    // Disabled when session is absent.
    clearPortalQueries()
    mocks.sessionRef = ref<Session | null>(null)
    const disabledFn = vi.fn(async () => 'never')
    const DisabledHarness = defineComponent({
      setup() {
        usePortalQuery({ key: ['items', 'disabled'], queryFn: disabledFn })
        return () => null
      },
    })
    track(mount(DisabledHarness))
    await flushPromises()
    expect(disabledFn).not.toHaveBeenCalled()

    // Explicitly disabled with an active session.
    mocks.sessionRef = ref<Session | null>({
      access_token: 'tok-active',
      user: { id: 'actor-1' },
    } as Session)
    const explicitFalseFn = vi.fn(async () => 'never-false')
    const getterFalseFn = vi.fn(async () => 'never-getter')
    const toggledEnabled = ref(false)
    const toggledFn = vi.fn(async () => 'loaded-after-toggle')
    const ExplicitDisabledHarness = defineComponent({
      setup() {
        usePortalQuery({ key: ['items', 'explicit-false'], queryFn: explicitFalseFn, enabled: false })
        usePortalQuery({ key: ['items', 'getter-false'], queryFn: getterFalseFn, enabled: () => false })
        usePortalQuery({ key: ['items', 'toggled'], queryFn: toggledFn, enabled: toggledEnabled })
        return () => null
      },
    })
    track(mount(ExplicitDisabledHarness))
    await flushPromises()
    expect(explicitFalseFn).not.toHaveBeenCalled()
    expect(getterFalseFn).not.toHaveBeenCalled()
    expect(toggledFn).not.toHaveBeenCalled()

    toggledEnabled.value = true
    await flushPromises()
    expect(toggledFn).toHaveBeenCalledTimes(1)
  })

  it('supports caching, writable refs, reload, and 42501 eviction in useScopedRead', async () => {
    const rpc = ref<ScopedRpc | undefined>(vi.fn(async () => null) as unknown as ScopedRpc)
    const read = vi
      .fn<(r: ScopedRpc, key: string, signal?: AbortSignal) => Promise<{ label: string }>>()
      .mockResolvedValueOnce({ label: 'v1' })
      .mockResolvedValueOnce({ label: 'v2' })
      .mockRejectedValueOnce(Object.assign(new Error('denied'), { code: '42501', status: 403 }))

    let first!: ReturnType<typeof useScopedRead<{ label: string }>>
    const First = defineComponent({
      setup() {
        first = useScopedRead(rpc, () => 'row-1', read, 0, { cacheKey: 'test-scoped', ttlMs: 30_000 })
        return () => null
      },
    })
    const firstWrapper = track(mount(First))
    await flushPromises()

    const expectedKey = portalQueryKey('actor-1', 'jobs.read,courses.read', 'sr:test-scoped', 'row-1')
    expect(read).toHaveBeenCalledTimes(1)
    expect(first.value.value).toEqual({ label: 'v1' })
    expect(peekPortalQuery<{ label: string }>(expectedKey)).toEqual({ label: 'v1' })

    // Writable value ref syncs directly to portalQueryClient cache.
    first.value.value = { label: 'optimistic' }
    expect(peekPortalQuery<{ label: string }>(expectedKey)).toEqual({ label: 'optimistic' })
    firstWrapper.unmount()

    // Remount hits cache without invoking read again.
    let second!: ReturnType<typeof useScopedRead<{ label: string }>>
    const Second = defineComponent({
      setup() {
        second = useScopedRead(rpc, () => 'row-1', read, 0, { cacheKey: 'test-scoped', ttlMs: 30_000 })
        return () => null
      },
    })
    track(mount(Second))
    await flushPromises()
    expect(second.value.value).toEqual({ label: 'optimistic' })
    expect(read).toHaveBeenCalledTimes(1)

    // reload() clears cache and fetches fresh value.
    second.reload()
    await flushPromises()
    expect(read).toHaveBeenCalledTimes(2)
    expect(second.value.value).toEqual({ label: 'v2' })

    // 42501 eviction clears value and cache and marks state denied.
    second.reload()
    await flushPromises()
    expect(read).toHaveBeenCalledTimes(3)
    expect(second.state.value).toBe('denied')
    expect(second.value.value).toBeUndefined()
    expect(peekPortalQuery<{ label: string }>(expectedKey)).toBeUndefined()
  })

  it('supports caching, writable refs, reloadAndWait, and 42501 eviction in useCourseQuery', async () => {
    const read = vi
      .fn<() => Promise<{ title: string }>>()
      .mockResolvedValueOnce({ title: 'Course v1' })
      .mockResolvedValueOnce({ title: 'Course v2' })
      .mockRejectedValueOnce(Object.assign(new Error('denied'), { code: '42501', status: 403 }))

    let first!: ReturnType<typeof useCourseQuery<{ title: string }>>
    const First = defineComponent({
      setup() {
        first = useCourseQuery(() => 'run-1', read, { cacheKey: 'test-course' })
        return () => null
      },
    })
    const firstWrapper = track(mount(First))
    await flushPromises()

    const expectedKey = portalQueryKey('actor-1', 'jobs.read,courses.read', 'cq:test-course', 'run-1')
    expect(read).toHaveBeenCalledTimes(1)
    expect(first.value.value).toEqual({ title: 'Course v1' })
    expect(peekPortalQuery<{ title: string }>(expectedKey)).toEqual({ title: 'Course v1' })

    first.value.value = { title: 'Edited locally' }
    expect(first.value.value).toEqual({ title: 'Edited locally' })
    firstWrapper.unmount()

    let second!: ReturnType<typeof useCourseQuery<{ title: string }>>
    const Second = defineComponent({
      setup() {
        second = useCourseQuery(() => 'run-1', read, { cacheKey: 'test-course' })
        return () => null
      },
    })
    track(mount(Second))
    await flushPromises()
    expect(read).toHaveBeenCalledTimes(1)
    expect(second.value.value).toEqual({ title: 'Course v1' })

    await second.reloadAndWait()
    expect(read).toHaveBeenCalledTimes(2)
    expect(second.value.value).toEqual({ title: 'Course v2' })

    await second.reloadAndWait()
    expect(read).toHaveBeenCalledTimes(3)
    expect(second.status.value).toBe('denied')
    expect(second.value.value).toBeUndefined()
    expect(peekPortalQuery<{ title: string }>(expectedKey)).toBeUndefined()
  })

  it('removes idle entries without aborting in-flight inactive fetches during invalidateDomainQueries', async () => {
    const idleKey = portalDomainKey('actor-1', 'agenda:idle')
    await fetchPortalQuery({ userId: 'actor-1', key: 'agenda:idle', ttlMs: 30_000 }, async () => 'stale')
    expect(peekPortalQuery<string>(idleKey)).toBe('stale')

    const inflight = deferred<string>()
    let aborted = false
    const promise = fetchPortalQuery(
      { userId: 'actor-1', key: 'agenda:events', ttlMs: 30_000 },
      async (signal) => {
        signal.addEventListener('abort', () => {
          aborted = true
        })
        return inflight.promise
      },
    )

    invalidateDomainQueries('agenda')
    expect(peekPortalQuery<string>(idleKey)).toBeUndefined()
    expect(aborted).toBe(false)

    inflight.resolve('fresh-events')
    expect(await promise).toBe('fresh-events')
    expect(aborted).toBe(false)
  })
})
