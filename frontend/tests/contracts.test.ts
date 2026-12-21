import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import { uploadDocument } from '../app/lib/document-upload'
import {
  registrationPayload,
  contractRecords,
  authorizedPdf,
  acknowledge,
  setContractStatus,
  type Contract,
} from '../app/lib/contracts'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const version = '53536fae-7551-431c-b15e-f0e035a261f9'
const now = '2026-03-01T00:00:00Z'
it('keeps company and delegated contract uploads disjoint and PDF-only', async () => {
  const {
    ctx: { client, session, signal },
  } = fixture()
  const config = { supabaseUrl: 'https://example.invalid/api', supabasePublishableKey: 'example' }
  const target = { scope: 'organisation', kind: 'organisation_contract', organisationId: id } as const
  const document = {
    id,
    current_version_id: version,
    owner_id: actor,
    status: 'clean',
    kind: target.kind,
    scope: 'personal',
  }
  const send = vi
    .fn()
    .mockResolvedValueOnce(Response.json({ document }))
    .mockResolvedValueOnce(Response.json({ document: { ...document, kind: 'contract', owner_id: id } }))
  vi.stubGlobal('fetch', send)
  try {
    const pdf = new File(['pdf'], 'Test.pdf')
    await expect(
      uploadDocument(client, session, config, target, new File(['x'], 'Test.png'), version, signal),
    ).rejects.toThrow('file_type')
    await uploadDocument(client, session, config, target, pdf, version, signal)
    await uploadDocument(
      client,
      session,
      config,
      { scope: 'personal', kind: 'contract', ownerId: id },
      pdf,
      version,
      signal,
    )
    expect(send).toHaveBeenCalledTimes(2)
    expect(Object.fromEntries(send.mock.calls[0]![1].body)).toEqual({
      kind: target.kind,
      file: pdf,
      client_id: version,
      contract_organisation_id: id,
    })
    expect(Object.fromEntries(send.mock.calls[1]![1].body)).toEqual({
      kind: 'contract',
      file: pdf,
      client_id: version,
      scope: 'personal',
      owner_id: id,
    })
  } finally {
    vi.unstubAllGlobals()
  }
})
const row: Contract = {
  id,
  user_id: actor,
  user_name: 'Beispiel',
  title: 'Vertrag',
  kind: 'master',
  version: 1,
  status: 'active',
  effective_from: now,
  created_at: now,
  expires_at: null,
  acknowledged_at: null,
  document_id: id,
  document_version_id: version,
  sha256: 'b'.repeat(64),
}
function fixture() {
  const session = { user: { id: actor }, access_token: 'example' } as Session
  const responses: Record<string, unknown> = {
    commercial_access: { can_manage_contracts: true },
    contract_records: [row],
  }
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    eq: vi.fn().mockReturnThis(),
    order: vi.fn().mockReturnThis(),
    range: vi.fn().mockReturnThis(),
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => ({ data: responses[key] }),
  }))
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
  } as unknown as SupabaseClient
  const ctx = { client, session, signal: new AbortController().signal, permissions: ['contracts.manage'] }
  return { ctx, responses, rpc }
}
it('binds addenda to the same lecturer and approved registration candidates', () => {
  const draft = { title: ' Nachtrag ', kind: 'addendum' as const, start: now, end: '', parent: id, version }
  const options = [{ version_id: version, file_name: 'Vertrag.pdf' }]
  expect(() => registrationPayload(id, draft, [row], options)).toThrow('contract_mismatch')
  expect(() => registrationPayload(actor, draft, [row], [])).toThrow('contract_mismatch')
  expect(() => registrationPayload(actor, { ...draft, end: now }, [row], options)).toThrow('dates')
  expect(registrationPayload(actor, draft, [row], options)).toMatchObject({
    p_title: 'Nachtrag',
    p_user_id: actor,
    p_parent_id: id,
    p_document_version_id: version,
  })
})
it('denies foreign records in personal scope, rechecks manager grants and rejects stale versions', async () => {
  const { ctx, responses, rpc } = fixture()
  responses.contract_records = [{ ...row, user_id: id }]
  await expect(contractRecords(ctx, false)).rejects.toThrow('contract_mismatch')
  responses.contract_records = [{ ...row, version: 2 }]
  await expect(setContractStatus(ctx, row)).rejects.toThrow('changed')
  responses.commercial_access = { can_manage_contracts: false }
  await expect(contractRecords(ctx, true)).rejects.toThrow('denied')
  expect(rpc.mock.calls.map(([key]) => key)).not.toContain('set_contract_status')
})
it('matches a delegated PDF against the visible version and document pair', async () => {
  const { ctx, responses } = fixture()
  const foreign = { ...row, user_id: id }
  responses.document_index = [{ id: version, document_id: actor }]
  await expect(authorizedPdf(ctx, foreign)).rejects.toThrow('contract_mismatch')
  responses.document_index = [{ id: version, document_id: id }]
  await expect(authorizedPdf(ctx, foreign)).resolves.toMatchObject({
    contractId: id,
    versionId: version,
    sha256: row.sha256,
  })
})
it('acknowledges the exact digest for own records only', async () => {
  const { ctx, rpc } = fixture()
  await expect(acknowledge(ctx, { ...row, user_id: id }, actor)).rejects.toThrow('denied')
  await acknowledge(ctx, row, actor)
  expect(rpc).toHaveBeenCalledExactlyOnceWith('acknowledge_contract', {
    p_contract_id: id,
    p_client_id: actor,
    p_sha256: row.sha256,
  })
})
