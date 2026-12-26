const REQUEST_ID_RE = /^[A-Za-z0-9_-]{1,64}$/
const DEFAULT_MAX_AGE_MS = 60_000

let lastError: { id: string; ts: number } | undefined

/** Validates and trims an opaque correlation ID (`x-request-id` / RFC 9457 `request_id`). */
export function normalizeRequestId(raw: unknown): string | undefined {
  if (typeof raw !== 'string') return undefined
  const trimmed = raw.trim()
  return REQUEST_ID_RE.test(trimmed) ? trimmed : undefined
}

/** Stores the most recent error request ID with a timestamp for correlation hints. */
export function recordErrorRequestId(raw: unknown): string | undefined {
  const id = normalizeRequestId(raw)
  if (!id) return undefined
  lastError = { id, ts: Date.now() }
  return id
}

/** Records `x-request-id` from a failed HTTP `Response` without reading its body. */
export function recordResponseRequestId(response: Response): string | undefined {
  if (!response || response.ok) return undefined
  return recordErrorRequestId(response.headers?.get?.('x-request-id'))
}

/** Returns the most recent error request ID if recorded within `maxAgeMs` milliseconds. */
export function getRecentErrorRequestId(maxAgeMs = DEFAULT_MAX_AGE_MS): string | undefined {
  if (!lastError) return undefined
  if (Date.now() - lastError.ts > maxAgeMs) {
    lastError = undefined
    return undefined
  }
  return lastError.id
}

/** Clears the cached error request ID (intended for tests and session resets). */
export function clearRecentErrorRequestId(): void {
  lastError = undefined
}

/** Appends a compact `(Ref: #<id>)` suffix once when `requestId` is valid. */
export function formatErrorWithRequestId(message: string, requestId?: string | null): string {
  const id = normalizeRequestId(requestId)
  if (!id) return message
  const tag = `(Ref: #${id})`
  return message.includes(tag) ? message : `${message} ${tag}`
}
