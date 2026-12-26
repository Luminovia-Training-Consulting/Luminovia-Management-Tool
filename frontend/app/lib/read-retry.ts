import type { SupabaseClient, Session } from '@supabase/supabase-js'
import { formatErrorWithRequestId, getRecentErrorRequestId, normalizeRequestId } from './request-correlation'

export { formatErrorWithRequestId }

export const READ_RETRY_DELAYS_MS = [120, 350, 750] as const

const ZERO_RETRY_DELAYS_MS = [0, 0, 0] as const

const TRANSIENT_READ_HTTP_STATUSES = new Set([429, 502, 503, 504, 520, 522, 523, 524])
const NON_RETRYABLE_HTTP_STATUSES = new Set([400, 401, 403, 404, 408, 409, 410, 412, 422, 500])
const TRANSIENT_READ_ERROR_CODES = new Set([
  'finance_busy',
  'import_busy',
  'finance_unavailable',
  'portal_unavailable',
  'PT503',
  'PGRST000',
])
const TRANSIENT_CODE_MESSAGE_PATTERNS = [
  'finance_busy',
  'import_busy',
  'finance_unavailable',
  'portal_unavailable',
  'PT503',
  'PGRST000',
] as const
const NETWORK_TYPE_ERROR_PATTERN = /fetch|network|load failed|connection|socket/i

const exhaustedReadErrors = new WeakSet<object>()
const refreshInflight = new WeakMap<SupabaseClient, { userId: string; promise: Promise<Session | null> }>()

export type RpcErrorKind =
  | 'aborted'
  | 'offline'
  | 'auth'
  | 'forbidden'
  | 'not_found'
  | 'conflict'
  | 'validation'
  | 'transient'
  | 'fatal'

export interface ReadRetryOptions {
  signal?: AbortSignal
  delaysMs?: readonly number[]
  onRetry?: (error: unknown, attempt: number, delayMs: number) => void
}

export function defaultReadRetryDelays(): readonly number[] {
  if (typeof process !== 'undefined' && Boolean(process.env?.VITEST)) {
    return ZERO_RETRY_DELAYS_MS
  }
  return READ_RETRY_DELAYS_MS
}

export function httpStatus(error: unknown, explicitStatus?: number): number | undefined {
  if (typeof explicitStatus === 'number' && Number.isFinite(explicitStatus)) {
    return explicitStatus
  }
  if (typeof error !== 'object' || error === null) return undefined
  if ('status' in error && error.status !== undefined && error.status !== null && error.status !== '') {
    const parsed = Number(error.status)
    if (Number.isFinite(parsed)) return parsed
  }
  if (
    'context' in error &&
    typeof error.context === 'object' &&
    error.context !== null &&
    'status' in error.context &&
    error.context.status !== undefined &&
    error.context.status !== null &&
    error.context.status !== ''
  ) {
    const parsed = Number(error.context.status)
    if (Number.isFinite(parsed)) return parsed
  }
  return undefined
}

export function errorMessage(error: unknown): string {
  if (typeof error === 'string') return error
  if (error instanceof Error) return error.message
  if (
    typeof error === 'object' &&
    error !== null &&
    'message' in error &&
    typeof error.message === 'string'
  ) {
    return error.message
  }
  return ''
}

/** Extracts a safe correlation ID from an error object, response headers, or recent error cache. */
export function extractRequestId(error: unknown): string | undefined {
  if (typeof error === 'object' && error !== null) {
    const rec = error as {
      request_id?: unknown
      requestId?: unknown
      details?: unknown
      context?: unknown
    }
    const direct = normalizeRequestId(rec.request_id) ?? normalizeRequestId(rec.requestId)
    if (direct) return direct
    if (typeof rec.details === 'object' && rec.details !== null && 'request_id' in rec.details) {
      const fromDetails = normalizeRequestId((rec.details as { request_id?: unknown }).request_id)
      if (fromDetails) return fromDetails
    }
    if (typeof rec.context === 'object' && rec.context !== null && 'headers' in rec.context) {
      const headers = (rec.context as { headers?: unknown }).headers
      if (typeof headers === 'object' && headers !== null && 'get' in headers) {
        const get = (headers as { get?: unknown }).get
        if (typeof get === 'function') {
          const fromHeader = normalizeRequestId(get.call(headers, 'x-request-id'))
          if (fromHeader) return fromHeader
        }
      }
    }
  }
  return getRecentErrorRequestId()
}

function errorCode(error: unknown): string {
  if (typeof error !== 'object' || error === null || !('code' in error)) return ''
  return typeof error.code === 'string' || typeof error.code === 'number' ? String(error.code) : ''
}

function errorName(error: unknown): string {
  if (typeof error !== 'object' || error === null || !('name' in error)) return ''
  return typeof error.name === 'string' ? error.name : ''
}

function isAbortError(error: unknown): boolean {
  return errorName(error) === 'AbortError'
}

function isOffline(): boolean {
  return typeof navigator !== 'undefined' && navigator.onLine === false
}

export function isReadErrorExhausted(error: unknown): boolean {
  return typeof error === 'object' && error !== null && exhaustedReadErrors.has(error)
}

export function markReadErrorExhausted(error: unknown): void {
  if (typeof error === 'object' && error !== null) {
    exhaustedReadErrors.add(error)
  }
}

export function isTransientReadError(error: unknown, status?: number): boolean {
  if (error === null || error === undefined || typeof error !== 'object') return false
  if (isOffline()) return false
  if (isAbortError(error)) return false
  const name = errorName(error)
  if (name === 'ZodError') return false
  if (name === 'TimeoutError') return false
  if (name === 'FunctionsFetchError' || name === 'FunctionsRelayError') return true

  const effectiveStatus = httpStatus(error, status)
  if (effectiveStatus !== undefined) {
    if (effectiveStatus === 0) return true
    if (NON_RETRYABLE_HTTP_STATUSES.has(effectiveStatus)) return false
    if (TRANSIENT_READ_HTTP_STATUSES.has(effectiveStatus)) return true
  }

  const code = errorCode(error)
  if (code && TRANSIENT_READ_ERROR_CODES.has(code)) return true

  const message = errorMessage(error)
  if (error instanceof TypeError && NETWORK_TYPE_ERROR_PATTERN.test(message)) return true
  if (name === 'FunctionsHttpError') return false

  return TRANSIENT_CODE_MESSAGE_PATTERNS.some((pattern) => message.includes(pattern))
}

export function classifyRpcError(error: unknown, status?: number): RpcErrorKind {
  if (isAbortError(error)) return 'aborted'
  if (isOffline() || (error instanceof Error && error.message === 'offline')) return 'offline'

  const effectiveStatus = httpStatus(error, status)
  const code = errorCode(error)
  const message = errorMessage(error)

  if (effectiveStatus === 401 || code === 'PGRST301' || code === 'PT401' || message === 'session_changed') {
    return 'auth'
  }
  if (effectiveStatus === 403 || code === '42501' || code === 'PT403' || message === 'denied') {
    return 'forbidden'
  }
  if (effectiveStatus === 404 || code === 'PGRST116' || code === 'PT404') {
    return 'not_found'
  }
  if (effectiveStatus === 409 || effectiveStatus === 412 || code === '40001' || code === 'PT409') {
    return 'conflict'
  }
  if (
    effectiveStatus === 400 ||
    effectiveStatus === 422 ||
    code === '22023' ||
    errorName(error) === 'ZodError'
  ) {
    return 'validation'
  }
  if (isTransientReadError(error, status)) return 'transient'
  return 'fatal'
}

export function sleepWithSignal(ms: number, signal?: AbortSignal): Promise<void> {
  if (signal?.aborted) {
    return Promise.reject(signal.reason ?? new DOMException('Aborted', 'AbortError'))
  }
  if (ms <= 0) return Promise.resolve()
  return new Promise((resolve, reject) => {
    const onAbort = () => {
      clearTimeout(timer)
      reject(signal?.reason ?? new DOMException('Aborted', 'AbortError'))
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort)
      resolve()
    }, ms)
    signal?.addEventListener('abort', onAbort, { once: true })
  })
}

/**
 * Deduplicate token refreshes per SupabaseClient so concurrent 401 responses
 * trigger a single auth refresh request for the same signed-in user.
 */
export async function refreshSessionOnAuthError(
  client: SupabaseClient,
  expected: Session,
): Promise<Session | null> {
  const auth = client?.auth
  if (!auth || typeof auth.refreshSession !== 'function') return null

  const existing = refreshInflight.get(client)
  if (existing && existing.userId === expected.user.id) {
    return existing.promise
  }

  const record = {
    userId: expected.user.id,
    promise: Promise.resolve()
      .then(async () => {
        try {
          const { data, error } = await auth.refreshSession()
          const fresh = data?.session
          if (error || !fresh || fresh.user.id !== expected.user.id || !fresh.access_token) {
            return null
          }
          return fresh
        } catch {
          return null
        }
      })
      .finally(() => {
        if (refreshInflight.get(client) === record) {
          refreshInflight.delete(client)
        }
      }),
  }

  refreshInflight.set(client, record)
  return record.promise
}

function jitteredRetryDelayMs(baseMs: number): number {
  if (baseMs <= 0) return 0
  return Math.round(baseMs * (0.75 + Math.random() * 0.5))
}

/**
 * Run an idempotent read with bounded transient retries and a WeakSet guard
 * so nested wrappers never multiply retry counts.
 */
export async function withReadRetry<T>(
  fn: (attempt: number) => Promise<T>,
  options: ReadRetryOptions = {},
): Promise<T> {
  const { signal, delaysMs = defaultReadRetryDelays(), onRetry } = options
  if (signal?.aborted) {
    throw signal.reason ?? new DOMException('Aborted', 'AbortError')
  }
  for (let attempt = 0; ; attempt++) {
    try {
      return await fn(attempt)
    } catch (error) {
      if (signal?.aborted) throw error
      if (isReadErrorExhausted(error)) throw error
      if (!isTransientReadError(error)) throw error
      const baseDelay = delaysMs[attempt]
      if (baseDelay === undefined) {
        markReadErrorExhausted(error)
        throw error
      }
      const delay = jitteredRetryDelayMs(baseDelay)
      onRetry?.(error, attempt, delay)
      await sleepWithSignal(delay, signal)
    }
  }
}
