import { describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, ref } from 'vue'
import { abortSignalAny, abortSignalTimeout } from '../app/lib/abort-signal'
import { safeRandomUuid } from '../app/lib/random-uuid'

const leaveGuards: Array<() => boolean> = []
vi.mock('vue-router', () => ({
  onBeforeRouteLeave: (guard: () => boolean) => {
    leaveGuards.push(guard)
  },
}))

const { useDirtyGuard } = await import('../app/composables/useDirtyGuard')

const UUID_V4_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/

describe('abortSignalAny', () => {
  it('returns an already aborted signal immediately', () => {
    const a = new AbortController()
    const b = new AbortController()
    const reason = new Error('boom')
    b.abort(reason)
    const combined = abortSignalAny([null, a.signal, undefined, b.signal])
    expect(combined.aborted).toBe(true)
    expect(combined.reason).toBe(reason)
  })

  it('aborts using fallback when AbortSignal.any is unavailable', () => {
    const original = AbortSignal.any
    Object.defineProperty(AbortSignal, 'any', { value: undefined, configurable: true })
    try {
      const a = new AbortController()
      const b = new AbortController()
      const removeA = vi.spyOn(a.signal, 'removeEventListener')
      const removeB = vi.spyOn(b.signal, 'removeEventListener')
      const combined = abortSignalAny([a.signal, b.signal])
      expect(combined.aborted).toBe(false)
      a.abort('stop')
      expect(combined.aborted).toBe(true)
      expect(combined.reason).toBe('stop')
      expect(removeA).toHaveBeenCalled()
      expect(removeB).toHaveBeenCalled()
    } finally {
      Object.defineProperty(AbortSignal, 'any', { value: original, configurable: true })
    }
  })
})

describe('abortSignalTimeout', () => {
  it('aborts with TimeoutError when AbortSignal.timeout is unavailable', async () => {
    vi.useFakeTimers()
    const original = AbortSignal.timeout
    Object.defineProperty(AbortSignal, 'timeout', { value: undefined, configurable: true })
    try {
      const signal = abortSignalTimeout(25)
      expect(signal.aborted).toBe(false)
      await vi.advanceTimersByTimeAsync(25)
      expect(signal.aborted).toBe(true)
      expect((signal.reason as Error)?.name).toBe('TimeoutError')
    } finally {
      Object.defineProperty(AbortSignal, 'timeout', { value: original, configurable: true })
      vi.useRealTimers()
    }
  })
})

describe('safeRandomUuid', () => {
  it('generates RFC 4122 v4 UUIDs across native, getRandomValues, and math fallbacks', () => {
    expect(safeRandomUuid()).toMatch(UUID_V4_RE)

    const originalCrypto = globalThis.crypto
    const getRandomValues = (arr: Uint8Array): Uint8Array => {
      for (let i = 0; i < arr.length; i += 1) arr[i] = (i * 17 + 3) & 0xff
      return arr
    }
    Object.defineProperty(globalThis, 'crypto', {
      value: { getRandomValues },
      configurable: true,
    })
    try {
      expect(safeRandomUuid()).toMatch(UUID_V4_RE)
    } finally {
      Object.defineProperty(globalThis, 'crypto', { value: originalCrypto, configurable: true })
    }

    Object.defineProperty(globalThis, 'crypto', { value: undefined, configurable: true })
    try {
      expect(safeRandomUuid()).toMatch(UUID_V4_RE)
    } finally {
      Object.defineProperty(globalThis, 'crypto', { value: originalCrypto, configurable: true })
    }
  })
})

describe('useDirtyGuard', () => {
  it('prompts on route leave only when dirty and attaches/removes beforeunload listener', async () => {
    leaveGuards.length = 0
    const dirty = ref(false)
    const addEventListener = vi.fn()
    const removeEventListener = vi.fn()
    const confirm = vi.fn().mockReturnValue(false)
    vi.stubGlobal('window', { addEventListener, removeEventListener, confirm })
    const scope = effectScope()
    try {
      scope.run(() => {
        useDirtyGuard(dirty, 'Verlassen?')
      })
      expect(leaveGuards).toHaveLength(1)
      expect(leaveGuards[0]?.()).toBe(true)
      expect(confirm).not.toHaveBeenCalled()
      expect(addEventListener).not.toHaveBeenCalled()

      dirty.value = true
      await nextTick()
      expect(addEventListener).toHaveBeenCalledWith('beforeunload', expect.any(Function))
      expect(leaveGuards[0]?.()).toBe(false)
      expect(confirm).toHaveBeenCalledWith('Verlassen?')
    } finally {
      scope.stop()
      expect(removeEventListener).toHaveBeenCalledWith('beforeunload', expect.any(Function))
      vi.unstubAllGlobals()
    }
  })
})
