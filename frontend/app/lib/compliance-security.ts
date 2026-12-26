import { saveBlob } from './document-download'
import { formatErrorWithRequestId, recordErrorRequestId } from './request-correlation'

export const GDPR_EXPORT_SCHEMA = 'luminovia.gdpr-export/1'
export const GDPR_DELETION_PHRASE_DE = 'KONTO LÖSCHEN'
export const GDPR_DELETION_PHRASE_EN = 'DELETE ACCOUNT'
export const GDPR_REASON_MAX_CHARS = 1000
export const WEBAUTHN_LABEL_MAX_CHARS = 80

export interface ComplianceApiOptions {
  baseUrl: string
  accessToken: string
  apikey?: string
  signal?: AbortSignal
}

export interface GdprRetentionNotice {
  category: string
  legal_basis: string
  retention_years: number
  description_de: string
  description_en: string
}

export interface GdprExportBundle {
  schema_version: string
  exported_at: string
  actor_id: string
  sha256: string
  sections: Record<string, unknown>
  retention_notices: GdprRetentionNotice[]
}

export interface GdprDeletionRequestPayload {
  confirmation_phrase: string
  acknowledge_legal_retention: boolean
  reason?: string
}

export interface GdprDeletionRequestResponse {
  request_id?: string
  status?: string
  requested_at?: string
  actor_confirmation?: string
  reason?: string
  retention_notices?: GdprRetentionNotice[]
}

export interface AuthSessionSummary {
  id: string
  created_at?: string | null
  updated_at?: string | null
  refreshed_at?: string | null
  not_after?: string | null
  user_agent?: string | null
  ip?: string | null
  aal?: string | null
  current?: boolean
  is_current?: boolean
}

export interface AuthSessionsResponse {
  sessions: AuthSessionSummary[]
  source?: 'auth_sessions' | 'current_only' | string
  current_session_id?: string
  current_only: boolean
  mode?: string
}

export interface RevokeAuthSessionPayload {
  session_id?: string
  revoke_others?: boolean
}

export interface RevokeAuthSessionResponse {
  revoked?: number | boolean
  session_id?: string | null
  revoke_others?: boolean
  db_revoked_count?: number
  db_supported?: boolean
  sse_disconnected?: boolean
  current_only?: boolean
  mode?: string
  status?: string
}

export interface WebAuthnPubKeyCredParam {
  alg: number
  type: 'public-key'
}

export interface WebAuthnRegistrationChallenge {
  challenge: string
  rp_id: string
  rp_name: string
  origin: string
  user_id: string
  user_name: string
  display_name: string
  exclude_credential_ids: string[]
  pub_key_cred_params: WebAuthnPubKeyCredParam[]
  attestation: string
  timeout_ms: number
  created_at_epoch_secs: number
  expires_at_epoch_secs: number
}

export interface WebAuthnRegisterPayload {
  challenge: string
  credential_id: string
  client_data_json: string
  authenticator_data: string
  label: string
}

export interface WebAuthnCredentialSummary {
  id: string
  label: string
  credential_id: string
  backup_eligible?: boolean
  backup_state?: boolean
  created_at: string
  last_used_at?: string | null
}

export interface WebAuthnCredentialsResponse {
  credentials: WebAuthnCredentialSummary[]
  available?: boolean
}

export interface WebhookDlqEntry {
  id: string
  subscription_id?: string
  event_id?: string
  event_type?: string
  attempts?: number
  last_error?: string | null
  occurred_at?: string
  available_at?: string
  state?: string
}

export interface WebhookDlqResponse {
  deliveries: WebhookDlqEntry[]
  count?: number
  limit?: number
}

export interface WebhookDlqReplayPayload {
  subscription_id?: string
  delivery_ids?: string[]
  company_id?: string
}

export interface WebhookDlqReplayResponse {
  replayed?: number
  replayed_count?: number
  replayed_ids?: string[]
  notified?: boolean
  skipped?: number
  status?: string
  mode?: string
  message?: string
}

/** Structured error raised by GDPR, session, WebAuthn, and webhook DLQ portal API calls. */
export class ComplianceApiError extends Error {
  readonly status: number
  readonly code?: string
  readonly request_id?: string

  constructor(message: string, status: number, code?: string, requestId?: string) {
    super(message)
    this.name = 'ComplianceApiError'
    this.status = status
    this.code = code
    this.request_id = requestId
  }
}

/** Accepts exact uppercase German or English GDPR deletion phrases after trimming whitespace. */
export function isGdprDeletionPhraseValid(raw: string): boolean {
  const trimmed = raw.trim()
  return trimmed === GDPR_DELETION_PHRASE_DE || trimmed === GDPR_DELETION_PHRASE_EN
}

/** Encodes binary bytes as unpadded base64url matching WebAuthn server verification. */
export function base64UrlEncode(buf: ArrayBuffer): string {
  const bytes = new Uint8Array(buf)
  let binary = ''
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i] ?? 0)
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '')
}

/** Decodes an unpadded or padded base64url string into a standalone `ArrayBuffer`. */
export function base64UrlDecode(encoded: string): ArrayBuffer {
  const normalized = encoded.replace(/-/g, '+').replace(/_/g, '/')
  const padLen = (4 - (normalized.length % 4)) % 4
  const binary = atob(normalized + '='.repeat(padLen))
  const buffer = new ArrayBuffer(binary.length)
  const view = new Uint8Array(buffer)
  for (let i = 0; i < binary.length; i++) {
    view[i] = binary.charCodeAt(i)
  }
  return buffer
}

/** Encodes UTF-8 text into a standalone `ArrayBuffer` compatible with strict `BufferSource` types. */
export function utf8ToArrayBuffer(value: string): ArrayBuffer {
  const bytes = new TextEncoder().encode(value)
  const buffer = new ArrayBuffer(bytes.byteLength)
  new Uint8Array(buffer).set(bytes)
  return buffer
}

/** Checks whether the current browser environment exposes the WebAuthn `PublicKeyCredential` API. */
export function isWebAuthnSupported(): boolean {
  return typeof window !== 'undefined' && Boolean(window.PublicKeyCredential)
}

/** Validates a user-facing passkey label against the server length and control-character policy. */
export function isValidPasskeyLabel(raw: string): boolean {
  if (/\p{Cc}/u.test(raw)) return false
  const trimmed = raw.trim()
  return trimmed.length >= 1 && trimmed.length <= WEBAUTHN_LABEL_MAX_CHARS
}

/** Returns true when at least one failed webhook delivery is eligible for DLQ replay. */
export function canReplayFailedDeliveries(count: number): boolean {
  return Number.isFinite(count) && count > 0
}

/** Formats a safe human-readable device/browser label for an authenticated session row. */
export function formatSessionLabel(session: AuthSessionSummary): string {
  const ua = session.user_agent?.trim() ?? ''
  if (!ua) return session.current || session.is_current ? 'Aktuelle Sitzung' : 'Unbekanntes Gerät'
  const browser = ua.includes('Edg/')
    ? 'Edge'
    : ua.includes('Firefox/')
      ? 'Firefox'
      : ua.includes('Chrome/')
        ? 'Chrome'
        : ua.includes('Safari/')
          ? 'Safari'
          : ''
  const os = ua.includes('Windows')
    ? 'Windows'
    : ua.includes('iPhone') || ua.includes('iPad')
      ? 'iOS'
      : ua.includes('Android')
        ? 'Android'
        : ua.includes('Mac OS') || ua.includes('Macintosh')
          ? 'macOS'
          : ua.includes('Linux')
            ? 'Linux'
            : ''
  if (browser && os) return `${browser} · ${os}`
  if (browser) return browser
  if (os) return os
  return ua.length > 60 ? `${ua.slice(0, 57)}…` : ua
}

/** Builds a dated filename for self-service GDPR JSON export bundles. */
export function buildGdprExportFilename(exportedAt?: string): string {
  const datePart =
    exportedAt && /^\d{4}-\d{2}-\d{2}/.test(exportedAt)
      ? exportedAt.slice(0, 10)
      : new Date().toISOString().slice(0, 10)
  return `luminovia-dsgvo-export-${datePart}.json`
}

/** Triggers a browser download of a JSON payload via the shared `saveBlob` helper. */
export function downloadJsonBlob(filename: string, data: unknown): void {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json;charset=utf-8' })
  saveBlob(blob, filename)
}

function portalApiUrl(baseUrl: string, path: string): URL {
  const trimmed = baseUrl.trim()
  if (!trimmed) throw new ComplianceApiError('API-Endpunkt ist nicht konfiguriert.', 0, 'endpoint_invalid')
  let endpoint: URL
  try {
    endpoint = new URL(trimmed)
  } catch {
    throw new ComplianceApiError('API-Endpunkt ist ungültig.', 0, 'endpoint_invalid')
  }
  const local = ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname)
  if (
    endpoint.username ||
    endpoint.password ||
    endpoint.search ||
    endpoint.hash ||
    (endpoint.protocol !== 'https:' && !(local && endpoint.protocol === 'http:'))
  ) {
    throw new ComplianceApiError('API-Endpunkt ist ungültig.', 0, 'endpoint_invalid')
  }
  const cleanPath = path.replace(/^\/+/, '')
  endpoint.pathname = `${endpoint.pathname.replace(/\/+$/, '')}/functions/v1/portal-api/v1/${cleanPath}`
  return endpoint
}

function buildHeaders(opts: ComplianceApiOptions, json: boolean): Record<string, string> {
  const headers: Record<string, string> = {
    Authorization: `Bearer ${opts.accessToken}`,
  }
  if (opts.apikey) headers.apikey = opts.apikey
  if (json) headers['Content-Type'] = 'application/json'
  return headers
}

const UNSAFE_ERROR_PATTERN =
  /<[a-z!/]|stack|traceback|\bat\s+\S+\(|SELECT\s+|INSERT\s+|UPDATE\s+|DELETE\s+FROM|ERROR:/i

function isSafeErrorText(text: string): boolean {
  if (!text || text.length > 240) return false
  return !UNSAFE_ERROR_PATTERN.test(text)
}

function sanitizeErrorCode(raw: unknown): string | undefined {
  if (typeof raw !== 'string') return undefined
  const trimmed = raw.trim()
  return /^[a-z0-9_.:-]{1,64}$/i.test(trimmed) ? trimmed : undefined
}

async function parseApiError(res: Response, fallback: string): Promise<ComplianceApiError> {
  let code: string | undefined
  let message = fallback
  let requestId = recordErrorRequestId(res.headers.get('x-request-id'))
  try {
    const contentType = (res.headers.get('content-type') ?? '').toLowerCase()
    if (contentType.includes('json')) {
      const body = (await res.json()) as {
        code?: unknown
        error?: unknown
        detail?: unknown
        message?: unknown
        title?: unknown
        request_id?: unknown
      }
      code = sanitizeErrorCode(body.code) ?? sanitizeErrorCode(body.error)
      if (body.request_id !== undefined) {
        requestId = recordErrorRequestId(body.request_id) ?? requestId
      }
      if (res.status < 500) {
        for (const candidate of [body.detail, body.message, body.title]) {
          if (typeof candidate === 'string' && isSafeErrorText(candidate.trim())) {
            message = candidate.trim()
            break
          }
        }
      }
    } else if (res.status < 500) {
      const text = (await res.text()).trim()
      if (isSafeErrorText(text)) message = text
    }
  } catch {
    // Keep safe fallback message when error payloads cannot be parsed.
  }
  return new ComplianceApiError(formatErrorWithRequestId(message, requestId), res.status, code, requestId)
}

async function fetchJson<T>(
  opts: ComplianceApiOptions,
  path: string,
  init: { method: 'GET' | 'POST'; body?: unknown; query?: Record<string, string>; fallbackError: string },
): Promise<T> {
  const url = portalApiUrl(opts.baseUrl, path)
  if (init.query) {
    for (const [key, value] of Object.entries(init.query)) {
      url.searchParams.set(key, value)
    }
  }
  const hasBody = init.body !== undefined
  const res = await fetch(url, {
    method: init.method,
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: opts.signal,
    headers: buildHeaders(opts, hasBody),
    ...(hasBody ? { body: JSON.stringify(init.body) } : {}),
  })
  if (!res.ok) throw await parseApiError(res, init.fallbackError)
  return (await res.json()) as T
}

/** Requests a signed GDPR/DSGVO self-export bundle (`luminovia.gdpr-export/1`). */
export async function requestGdprExport(opts: ComplianceApiOptions): Promise<GdprExportBundle> {
  return fetchJson<GdprExportBundle>(opts, 'gdpr_self_export', {
    method: 'POST',
    body: {},
    fallbackError: 'Der Datenexport konnte derzeit nicht erstellt werden.',
  })
}

/** Submits a GDPR Art. 17 account deletion request after verifying phrase and retention consent. */
export async function submitGdprDeletionRequest(
  opts: ComplianceApiOptions,
  payload: GdprDeletionRequestPayload,
): Promise<GdprDeletionRequestResponse> {
  if (!isGdprDeletionPhraseValid(payload.confirmation_phrase)) {
    throw new ComplianceApiError(
      'Bitte gib exakt „KONTO LÖSCHEN“ oder „DELETE ACCOUNT“ ein.',
      400,
      'invalid_confirmation_phrase',
    )
  }
  if (!payload.acknowledge_legal_retention) {
    throw new ComplianceApiError(
      'Bitte bestätige den Hinweis zu gesetzlichen Aufbewahrungsfristen.',
      400,
      'retention_not_acknowledged',
    )
  }
  const trimmedReason = payload.reason?.trim() ?? ''
  if (trimmedReason.length > GDPR_REASON_MAX_CHARS) {
    throw new ComplianceApiError(
      `Der Grund darf maximal ${GDPR_REASON_MAX_CHARS} Zeichen lang sein.`,
      400,
      'reason_too_long',
    )
  }
  const body: GdprDeletionRequestPayload = {
    confirmation_phrase: payload.confirmation_phrase.trim(),
    acknowledge_legal_retention: true,
    ...(trimmedReason ? { reason: trimmedReason } : {}),
  }
  return fetchJson<GdprDeletionRequestResponse>(opts, 'gdpr_deletion_request', {
    method: 'POST',
    body,
    fallbackError: 'Der Löschantrag konnte nicht übermittelt werden.',
  })
}

/** Lists active sessions for the signed-in user, normalizing array and envelope payloads. */
export async function listAuthSessions(opts: ComplianceApiOptions): Promise<AuthSessionsResponse> {
  const raw = await fetchJson<AuthSessionSummary[] | Partial<AuthSessionsResponse>>(opts, 'auth_sessions', {
    method: 'GET',
    fallbackError: 'Aktive Sitzungen konnten nicht geladen werden.',
  })
  if (Array.isArray(raw)) {
    return { sessions: raw, current_only: false }
  }
  const sessions = Array.isArray(raw.sessions) ? raw.sessions : []
  const source = typeof raw.source === 'string' ? raw.source : raw.mode
  const currentOnly =
    raw.current_only === true || raw.mode === 'current_only' || raw.source === 'current_only'
  return {
    sessions,
    current_only: currentOnly,
    ...(source !== undefined ? { source } : {}),
    ...(typeof raw.current_session_id === 'string' ? { current_session_id: raw.current_session_id } : {}),
    ...(raw.mode !== undefined ? { mode: raw.mode } : {}),
  }
}

/** Revokes a specific session or all other sessions for the signed-in user. */
export async function revokeAuthSession(
  opts: ComplianceApiOptions,
  payload: RevokeAuthSessionPayload,
): Promise<RevokeAuthSessionResponse> {
  const body: RevokeAuthSessionPayload = {
    ...(payload.session_id !== undefined ? { session_id: payload.session_id } : {}),
    ...(payload.revoke_others !== undefined ? { revoke_others: payload.revoke_others } : {}),
  }
  return fetchJson<RevokeAuthSessionResponse>(opts, 'auth_session_revoke', {
    method: 'POST',
    body,
    fallbackError: 'Die Sitzung konnte nicht beendet werden.',
  })
}

/** Requests a server-issued WebAuthn passkey registration challenge. */
export async function createWebAuthnChallenge(
  opts: ComplianceApiOptions,
): Promise<WebAuthnRegistrationChallenge> {
  return fetchJson<WebAuthnRegistrationChallenge>(opts, 'webauthn_challenge', {
    method: 'POST',
    body: {},
    fallbackError: 'Passkey-Registrierung ist derzeit nicht verfügbar.',
  })
}

/** Completes WebAuthn passkey registration using the exact Rust `WebAuthnRegisterRequest` payload. */
export async function registerWebAuthnCredential(
  opts: ComplianceApiOptions,
  payload: WebAuthnRegisterPayload,
): Promise<WebAuthnCredentialSummary> {
  if (!isValidPasskeyLabel(payload.label)) {
    throw new ComplianceApiError(
      `Bitte gib eine Bezeichnung mit 1 bis ${WEBAUTHN_LABEL_MAX_CHARS} Zeichen ein.`,
      400,
      'invalid_label',
    )
  }
  const body: WebAuthnRegisterPayload = {
    challenge: payload.challenge,
    credential_id: payload.credential_id,
    client_data_json: payload.client_data_json,
    authenticator_data: payload.authenticator_data,
    label: payload.label.trim(),
  }
  const raw = await fetchJson<
    WebAuthnCredentialSummary | { passkey: WebAuthnCredentialSummary; persistence?: string }
  >(opts, 'webauthn_register', {
    method: 'POST',
    body,
    fallbackError: 'Passkey konnte nicht registriert werden.',
  })
  return 'passkey' in raw && raw.passkey ? raw.passkey : (raw as WebAuthnCredentialSummary)
}

/** Lists registered WebAuthn passkeys for the signed-in user. */
export async function listWebAuthnCredentials(
  opts: ComplianceApiOptions,
): Promise<WebAuthnCredentialsResponse> {
  const raw = await fetchJson<WebAuthnCredentialSummary[] | Partial<WebAuthnCredentialsResponse>>(
    opts,
    'webauthn_credentials',
    {
      method: 'GET',
      fallbackError: 'Registrierte Passkeys konnten nicht geladen werden.',
    },
  )
  if (Array.isArray(raw)) {
    return { credentials: raw, available: true }
  }
  const credentials = Array.isArray(raw.credentials) ? raw.credentials : []
  return { credentials, available: raw.available !== false }
}

/** Revokes a registered WebAuthn passkey by server passkey `id`. */
export async function revokeWebAuthnCredential(opts: ComplianceApiOptions, id: string): Promise<void> {
  await fetchJson<unknown>(opts, 'webauthn_revoke', {
    method: 'POST',
    body: { id },
    fallbackError: 'Passkey konnte nicht entfernt werden.',
  })
}

function readAuthenticatorBuffer(response: AuthenticatorAttestationResponse): ArrayBuffer {
  const withAuthData = response as AuthenticatorAttestationResponse & {
    getAuthenticatorData?: () => ArrayBuffer
  }
  if (typeof withAuthData.getAuthenticatorData === 'function') {
    const authData = withAuthData.getAuthenticatorData()
    if (authData.byteLength > 0) return authData
  }
  return response.attestationObject
}

/** Runs challenge fetch, `navigator.credentials.create`, and server passkey registration. */
export async function performWebAuthnRegistration(
  opts: ComplianceApiOptions,
  rawLabel: string,
): Promise<WebAuthnCredentialSummary> {
  if (!isValidPasskeyLabel(rawLabel)) {
    throw new ComplianceApiError(
      `Bitte gib eine Bezeichnung mit 1 bis ${WEBAUTHN_LABEL_MAX_CHARS} Zeichen ein.`,
      400,
      'invalid_label',
    )
  }
  if (typeof navigator === 'undefined' || typeof navigator.credentials?.create !== 'function') {
    throw new ComplianceApiError(
      'Dieser Browser unterstützt keine Passkey-Erstellung.',
      0,
      'webauthn_unsupported',
    )
  }
  const label = rawLabel.trim()
  const challenge = await createWebAuthnChallenge(opts)
  const publicKey: PublicKeyCredentialCreationOptions = {
    challenge: base64UrlDecode(challenge.challenge),
    rp: { id: challenge.rp_id, name: challenge.rp_name },
    user: {
      id: utf8ToArrayBuffer(challenge.user_id),
      name: challenge.user_name,
      displayName: challenge.display_name,
    },
    pubKeyCredParams: challenge.pub_key_cred_params.map((item) => ({
      type: 'public-key' as const,
      alg: item.alg,
    })),
    excludeCredentials: challenge.exclude_credential_ids.map((id) => ({
      type: 'public-key' as const,
      id: base64UrlDecode(id),
    })),
    timeout: challenge.timeout_ms,
    attestation: challenge.attestation as AttestationConveyancePreference,
  }
  const created = await navigator.credentials.create({ publicKey, signal: opts.signal })
  if (!created || !(created instanceof PublicKeyCredential)) {
    throw new ComplianceApiError('Die Passkey-Erstellung wurde abgebrochen.', 0, 'webauthn_cancelled')
  }
  const response = created.response as AuthenticatorAttestationResponse
  return registerWebAuthnCredential(opts, {
    challenge: challenge.challenge,
    credential_id: base64UrlEncode(created.rawId),
    client_data_json: base64UrlEncode(response.clientDataJSON),
    authenticator_data: base64UrlEncode(readAuthenticatorBuffer(response)),
    label,
  })
}

/** Reads failed webhook dead-letter queue entries, filtered by company, subscription, and limit. */
export async function listWebhookDlq(
  opts: ComplianceApiOptions,
  params: { companyId?: string; subscriptionId?: string; limit?: number } = {},
): Promise<WebhookDlqResponse> {
  const query: Record<string, string> = {}
  if (params.companyId) query.company_id = params.companyId
  if (params.subscriptionId) query.subscription_id = params.subscriptionId
  if (params.limit !== undefined && Number.isFinite(params.limit) && params.limit > 0) {
    query.limit = String(Math.trunc(params.limit))
  }
  const raw = await fetchJson<
    WebhookDlqEntry[] | Partial<WebhookDlqResponse & { items?: WebhookDlqEntry[] }>
  >(opts, 'webhook_dlq', {
    method: 'GET',
    query,
    fallbackError: 'Fehlgeschlagene Webhook-Zustellungen konnten nicht geladen werden.',
  })
  if (Array.isArray(raw)) return { deliveries: raw }
  const deliveries = Array.isArray(raw.items)
    ? raw.items
    : Array.isArray(raw.deliveries)
      ? raw.deliveries
      : []
  return {
    deliveries,
    ...(typeof raw.count === 'number' ? { count: raw.count } : {}),
    ...(typeof raw.limit === 'number' ? { limit: raw.limit } : {}),
  }
}

/** Replays failed webhook deliveries from the dead-letter queue. */
export async function replayWebhookDlq(
  opts: ComplianceApiOptions,
  payload: WebhookDlqReplayPayload,
): Promise<WebhookDlqReplayResponse> {
  const body: WebhookDlqReplayPayload = {
    ...(payload.subscription_id !== undefined ? { subscription_id: payload.subscription_id } : {}),
    ...(payload.delivery_ids !== undefined ? { delivery_ids: payload.delivery_ids } : {}),
    ...(payload.company_id !== undefined ? { company_id: payload.company_id } : {}),
  }
  const raw = await fetchJson<WebhookDlqReplayResponse>(opts, 'webhook_dlq_replay', {
    method: 'POST',
    body,
    fallbackError: 'Fehlgeschlagene Zustellungen konnten nicht erneut eingereiht werden.',
  })
  const replayed = raw.replayed ?? raw.replayed_count
  return replayed !== undefined ? { ...raw, replayed } : raw
}
