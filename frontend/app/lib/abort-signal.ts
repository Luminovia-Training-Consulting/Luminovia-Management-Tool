function createTimeoutError(ms: number): Error {
  const message = `The operation timed out after ${ms} ms.`
  if (typeof DOMException === 'function') {
    return new DOMException(message, 'TimeoutError')
  }
  const error = new Error(message)
  error.name = 'TimeoutError'
  return error
}

export function abortSignalTimeout(ms: number): AbortSignal {
  if (typeof AbortSignal !== 'undefined' && typeof AbortSignal.timeout === 'function') {
    return AbortSignal.timeout(ms)
  }
  const controller = new AbortController()
  const timer = globalThis.setTimeout(
    () => {
      controller.abort(createTimeoutError(ms))
    },
    Math.max(0, ms),
  )
  controller.signal.addEventListener(
    'abort',
    () => {
      globalThis.clearTimeout(timer)
    },
    { once: true },
  )
  return controller.signal
}

export function abortSignalAny(signals: ReadonlyArray<AbortSignal | null | undefined>): AbortSignal {
  const active = signals.filter((signal): signal is AbortSignal => signal != null)
  if (active.length === 0) {
    return new AbortController().signal
  }
  if (active.length === 1) {
    return active[0]!
  }
  const aborted = active.find((signal) => signal.aborted)
  if (aborted) {
    return aborted
  }
  if (typeof AbortSignal !== 'undefined' && typeof AbortSignal.any === 'function') {
    return AbortSignal.any(active)
  }
  const controller = new AbortController()
  const cleanup = (): void => {
    for (const signal of active) {
      signal.removeEventListener('abort', onAbort)
    }
  }
  const onAbort = (event: Event): void => {
    cleanup()
    const source = event.target as AbortSignal | null
    controller.abort(source?.reason)
  }
  for (const signal of active) {
    signal.addEventListener('abort', onAbort, { once: true })
  }
  return controller.signal
}
