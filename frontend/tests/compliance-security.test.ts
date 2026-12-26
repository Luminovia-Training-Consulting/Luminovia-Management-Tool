import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  base64UrlDecode,
  base64UrlEncode,
  buildGdprExportFilename,
  canReplayFailedDeliveries,
  ComplianceApiError,
  createWebAuthnChallenge,
  formatSessionLabel,
  GDPR_EXPORT_SCHEMA,
  isGdprDeletionPhraseValid,
  isWebAuthnSupported,
  listAuthSessions,
  listWebhookDlq,
  registerWebAuthnCredential,
  replayWebhookDlq,
  requestGdprExport,
  revokeAuthSession,
  revokeWebAuthnCredential,
  submitGdprDeletionRequest,
} from '../app/lib/compliance-security'
import { clearRecentErrorRequestId, getRecentErrorRequestId } from '../app/lib/request-correlation'

function jsonResponse(
  body: unknown,
  status = 200,
  contentType = 'application/json',
  extraHeaders: Record<string, string> = {},
): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': contentType, ...extraHeaders },
  })
}

afterEach(() => {
  clearRecentErrorRequestId()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('compliance-security pure helpers', () => {
  it('validates exact trimmed GDPR deletion confirmation phrases', () => {
    expect(isGdprDeletionPhraseValid('KONTO LÖSCHEN')).toBe(true)
    expect(isGdprDeletionPhraseValid('  KONTO LÖSCHEN  ')).toBe(true)
    expect(isGdprDeletionPhraseValid('DELETE ACCOUNT')).toBe(true)
    expect(isGdprDeletionPhraseValid(' DELETE ACCOUNT ')).toBe(true)

    expect(isGdprDeletionPhraseValid('')).toBe(false)
    expect(isGdprDeletionPhraseValid('konto löschen')).toBe(false)
    expect(isGdprDeletionPhraseValid('delete account')).toBe(false)
    expect(isGdprDeletionPhraseValid('DELETE  ACCOUNT')).toBe(false)
    expect(isGdprDeletionPhraseValid('KONTO LOESCHEN')).toBe(false)
  })

  it('encodes and decodes unpadded base64url buffers without loss', () => {
    const empty = new ArrayBuffer(0)
    expect(base64UrlEncode(empty)).toBe('')
    expect(new Uint8Array(base64UrlDecode(''))).toEqual(new Uint8Array([]))

    const sample = new Uint8Array([0xfb, 0xff, 0xfe, 0x00, 0x3e, 0x3f])
    const encoded = base64UrlEncode(sample.buffer)
    expect(encoded).not.toMatch(/[+/=]/)
    expect(encoded).toBe('-__-AD4_')
    expect(new Uint8Array(base64UrlDecode(encoded))).toEqual(sample)
  })

  it('detects WebAuthn PublicKeyCredential support safely', () => {
    vi.stubGlobal('window', undefined)
    expect(isWebAuthnSupported()).toBe(false)

    vi.stubGlobal('window', {})
    expect(isWebAuthnSupported()).toBe(false)

    vi.stubGlobal('window', { PublicKeyCredential: function PublicKeyCredential() {} })
    expect(isWebAuthnSupported()).toBe(true)
  })

  it('checks whether failed webhook deliveries can be replayed', () => {
    expect(canReplayFailedDeliveries(0)).toBe(false)
    expect(canReplayFailedDeliveries(-2)).toBe(false)
    expect(canReplayFailedDeliveries(Number.NaN)).toBe(false)
    expect(canReplayFailedDeliveries(1)).toBe(true)
    expect(canReplayFailedDeliveries(7)).toBe(true)
  })

  it('formats readable device and browser session labels', () => {
    expect(
      formatSessionLabel({
        id: 's1',
        user_agent:
          'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/537.36 Chrome/130.0.0.0 Safari/537.36',
      }),
    ).toBe('Chrome · macOS')
    expect(
      formatSessionLabel({
        id: 's2',
        user_agent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:132.0) Gecko/20100101 Firefox/132.0',
      }),
    ).toBe('Firefox · Windows')
    expect(
      formatSessionLabel({
        id: 's3',
        user_agent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1',
      }),
    ).toBe('Safari · iOS')
    expect(
      formatSessionLabel({
        id: 's4',
        user_agent: 'Mozilla/5.0 (X11; Linux x86_64) Chrome/130.0.0.0 Edg/130.0.0.0',
      }),
    ).toBe('Edge · Linux')
    expect(formatSessionLabel({ id: 's5', current: true })).toBe('Aktuelle Sitzung')
    expect(formatSessionLabel({ id: 's6' })).toBe('Unbekanntes Gerät')
    expect(formatSessionLabel({ id: 's7', user_agent: 'x'.repeat(80) })).toHaveLength(58)
  })

  it('builds dated GDPR export filenames', () => {
    expect(buildGdprExportFilename('2026-12-26T10:30:00Z')).toBe('luminovia-dsgvo-export-2026-12-26.json')
  })
})

describe('compliance-security API wrappers', () => {
  const baseOpts = {
    baseUrl: 'https://portal.example.test',
    accessToken: 'jwt-test-token',
    apikey: 'pub-test-key',
  }

  it('requests a GDPR export bundle and masks internal 500 error details with Ref ID', async () => {
    const bundle = {
      schema_version: GDPR_EXPORT_SCHEMA,
      exported_at: '2026-12-26T10:30:00Z',
      actor_id: 'usr-1',
      sha256: 'a'.repeat(64),
      sections: { profile: { name: 'Ada' } },
      retention_notices: [
        {
          category: 'tax_and_invoices',
          legal_basis: 'GoBD / § 147 AO / § 257 HGB',
          retention_years: 10,
          description_de: '10 Jahre Aufbewahrung.',
          description_en: '10-year retention.',
        },
      ],
    }
    const fetchMock = vi.fn().mockResolvedValueOnce(jsonResponse(bundle))
    vi.stubGlobal('fetch', fetchMock)

    const result = await requestGdprExport(baseOpts)
    expect(result).toEqual(bundle)
    const [url, init] = fetchMock.mock.calls[0] as [URL, RequestInit]
    expect(url.toString()).toBe('https://portal.example.test/functions/v1/portal-api/v1/gdpr_self_export')
    expect(init.method).toBe('POST')
    expect(init.headers).toEqual({
      Authorization: 'Bearer jwt-test-token',
      apikey: 'pub-test-key',
      'Content-Type': 'application/json',
    })

    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        { code: 'internal_error', detail: 'SELECT * FROM secret_table failed', request_id: '9001' },
        500,
        'application/problem+json',
      ),
    )
    await expect(requestGdprExport(baseOpts)).rejects.toMatchObject({
      name: 'ComplianceApiError',
      status: 500,
      code: 'internal_error',
      request_id: '9001',
      message: 'Der Datenexport konnte derzeit nicht erstellt werden. (Ref: #9001)',
    })
    expect(getRecentErrorRequestId()).toBe('9001')
  })

  it('validates and submits GDPR deletion requests', async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse({ request_id: 'del-1', status: 'queued', retention_notices: [] }))
    vi.stubGlobal('fetch', fetchMock)

    await expect(
      submitGdprDeletionRequest(baseOpts, {
        confirmation_phrase: 'delete account',
        acknowledge_legal_retention: true,
      }),
    ).rejects.toBeInstanceOf(ComplianceApiError)
    await expect(
      submitGdprDeletionRequest(baseOpts, {
        confirmation_phrase: 'KONTO LÖSCHEN',
        acknowledge_legal_retention: false,
      }),
    ).rejects.toBeInstanceOf(ComplianceApiError)
    expect(fetchMock).not.toHaveBeenCalled()

    const res = await submitGdprDeletionRequest(baseOpts, {
      confirmation_phrase: '  KONTO LÖSCHEN  ',
      acknowledge_legal_retention: true,
      reason: '  Nicht mehr benötigt  ',
    })
    expect(res.request_id).toBe('del-1')
    const [url, init] = fetchMock.mock.calls[0] as [URL, RequestInit]
    expect(url.toString()).toBe(
      'https://portal.example.test/functions/v1/portal-api/v1/gdpr_deletion_request',
    )
    expect(JSON.parse(String(init.body))).toEqual({
      confirmation_phrase: 'KONTO LÖSCHEN',
      acknowledge_legal_retention: true,
      reason: 'Nicht mehr benötigt',
    })
  })

  it('lists and revokes authenticated sessions using exact Rust response shapes', async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        jsonResponse({
          source: 'current_only',
          current_session_id: 's-1',
          sessions: [{ id: 's-1', current: true, aal: 'aal2' }],
        }),
      )
      .mockResolvedValueOnce(jsonResponse({ revoked: true, db_revoked_count: 2, revoke_others: true }))
    vi.stubGlobal('fetch', fetchMock)

    const listed = await listAuthSessions(baseOpts)
    expect(listed.source).toBe('current_only')
    expect(listed.current_only).toBe(true)
    expect(listed.current_session_id).toBe('s-1')
    expect(listed.sessions).toHaveLength(1)

    const res = await revokeAuthSession(baseOpts, { revoke_others: true })
    expect(res.revoked).toBe(true)
    expect(res.db_revoked_count).toBe(2)
    const [url, init] = fetchMock.mock.calls[1] as [URL, RequestInit]
    expect(url.toString()).toBe('https://portal.example.test/functions/v1/portal-api/v1/auth_session_revoke')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ revoke_others: true })
  })

  it('aligns WebAuthn payloads to Rust deny_unknown_fields structs', async () => {
    const passkey = {
      id: 'pk-1',
      label: 'Work Laptop',
      credential_id: 'cred-b64url',
      created_at: '2026-12-26T10:30:00Z',
    }
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse({ challenge: 'ch-1' }))
      .mockResolvedValueOnce(jsonResponse({ passkey, persistence: 'session_runtime' }, 201))
      .mockResolvedValueOnce(jsonResponse({ revoked: true, id: 'pk-1' }))
    vi.stubGlobal('fetch', fetchMock)

    await createWebAuthnChallenge(baseOpts)
    const call0 = fetchMock.mock.calls[0]?.[1] as RequestInit | undefined
    expect(JSON.parse(String(call0?.body))).toEqual({})

    const registered = await registerWebAuthnCredential(baseOpts, {
      challenge: 'ch-1',
      credential_id: 'cred-b64url',
      client_data_json: 'client-data',
      authenticator_data: 'auth-data',
      label: '  Work Laptop  ',
    })
    expect(registered).toEqual(passkey)
    const call1 = fetchMock.mock.calls[1]?.[1] as RequestInit | undefined
    expect(JSON.parse(String(call1?.body))).toEqual({
      challenge: 'ch-1',
      credential_id: 'cred-b64url',
      client_data_json: 'client-data',
      authenticator_data: 'auth-data',
      label: 'Work Laptop',
    })

    await revokeWebAuthnCredential(baseOpts, 'pk-1')
    const call2 = fetchMock.mock.calls[2]?.[1] as RequestInit | undefined
    expect(JSON.parse(String(call2?.body))).toEqual({ id: 'pk-1' })
  })

  it('lists and replays webhook DLQ entries and surfaces 503 unavailability with Ref ID', async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        jsonResponse({
          items: [{ id: 'del-1', subscription_id: 'hook-1', event_type: 'course.updated', attempts: 5 }],
          count: 1,
          limit: 20,
        }),
      )
      .mockResolvedValueOnce(
        jsonResponse({ replayed_count: 3, replayed_ids: ['a', 'b', 'c'], status: 'replayed' }),
      )
      .mockResolvedValueOnce(
        jsonResponse(
          { code: 'dlq_replay_unavailable', detail: 'Replay disabled' },
          503,
          'application/problem+json',
          { 'x-request-id': '4242' },
        ),
      )
    vi.stubGlobal('fetch', fetchMock)

    const listed = await listWebhookDlq(baseOpts, { companyId: 'co-1', subscriptionId: 'hook-1', limit: 20 })
    const listUrl = fetchMock.mock.calls[0]?.[0] as URL
    expect(listUrl.searchParams.get('company_id')).toBe('co-1')
    expect(listUrl.searchParams.get('subscription_id')).toBe('hook-1')
    expect(listUrl.searchParams.get('limit')).toBe('20')
    expect(listed.deliveries).toHaveLength(1)
    expect(listed.count).toBe(1)

    const ok = await replayWebhookDlq(baseOpts, { subscription_id: 'hook-1', company_id: 'co-1' })
    expect(ok.replayed).toBe(3)
    expect(ok.replayed_count).toBe(3)
    const [url, init] = fetchMock.mock.calls[1] as [URL, RequestInit]
    expect(url.toString()).toBe('https://portal.example.test/functions/v1/portal-api/v1/webhook_dlq_replay')
    expect(JSON.parse(String(init.body))).toEqual({ subscription_id: 'hook-1', company_id: 'co-1' })

    await expect(replayWebhookDlq(baseOpts, { subscription_id: 'hook-1' })).rejects.toMatchObject({
      name: 'ComplianceApiError',
      status: 503,
      code: 'dlq_replay_unavailable',
      request_id: '4242',
      message: 'Fehlgeschlagene Zustellungen konnten nicht erneut eingereiht werden. (Ref: #4242)',
    })
  })
})
