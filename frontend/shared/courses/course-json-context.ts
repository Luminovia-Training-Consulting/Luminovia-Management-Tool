/** Keep the original error for retry classification, including frozen SDK errors. */
type FailureContext = {
  material?: number
  status?: number
  step?: 'lookup' | 'upload'
}
const context = new WeakMap<object, FailureContext>()

export function courseJsonContext(error: unknown): FailureContext {
  if (!error || typeof error !== 'object') return {}
  const status = 'status' in error && typeof error.status === 'number' ? error.status : undefined
  return { status, ...context.get(error) }
}

export function courseJsonFailure(error: unknown, detail: FailureContext): never {
  if (error && typeof error === 'object') context.set(error, { ...context.get(error), ...detail })
  throw error
}

/** Reuse the reviewed client ID only after transport or temporary gateway failures. */
export function temporaryUploadFailure(error: unknown) {
  const { step, status } = courseJsonContext(error)
  if (step !== 'upload') return false
  if (status) return [408, 429, 502, 503, 504].includes(status)
  return (
    error instanceof Error &&
    'transport' in error &&
    (error.transport === 'timeout' || error.transport === 'network')
  )
}

const temporaryHttpStatuses = [408, 502, 503, 504]
const temporaryPgCodes = ['40001', '40P01', '57014']

/** Classify temporary HTTP, database, timeout, or browser network failures safe to retry. */
export function temporaryRpcFailure(error: unknown): boolean {
  const { status } = courseJsonContext(error)
  if (status !== undefined && temporaryHttpStatuses.includes(status)) return true
  if (!error || typeof error !== 'object') return false
  const code = 'code' in error && typeof error.code === 'string' ? error.code : ''
  if (temporaryPgCodes.includes(code)) return true
  if ('name' in error && error.name === 'TimeoutError') return true
  if ('transport' in error && (error.transport === 'timeout' || error.transport === 'network')) return true
  if (error instanceof TypeError && /fetch|network|load failed/i.test(error.message)) return true
  if (
    code === '' &&
    'message' in error &&
    typeof error.message === 'string' &&
    /failed to fetch|networkerror|load failed/i.test(error.message)
  )
    return true
  return false
}

/** Classify browser transport failures so a batch can retry and pause consistently. */
export function courseJsonUploadFailure(error: unknown, signal?: AbortSignal): never {
  signal?.throwIfAborted()
  const status =
    error instanceof Error && /^HTTP [1-5]\d{2}$/.test(error.message)
      ? Number(error.message.slice(-3))
      : undefined
  const transport =
    error !== null && typeof error === 'object' && 'name' in error && error.name === 'TimeoutError'
      ? 'timeout'
      : error instanceof TypeError && /fetch|network|load failed/i.test(error.message)
        ? 'network'
        : undefined
  const failure = transport
    ? Object.assign(new Error('course_json_transfer_' + transport, { cause: error }), { transport })
    : error
  return courseJsonFailure(failure, {
    step: 'upload',
    ...(status === undefined ? {} : { status }),
  })
}
