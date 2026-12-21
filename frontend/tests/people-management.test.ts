import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import { roleChange, invitePerson, accountCompanies, changeLink } from '../app/lib/people-management'
import { attestQualification } from '../app/lib/people-details'
import { saveCompanyFields, freshFields, editFields } from '../app/lib/company-edits'
import { reviewContract, membershipCompanies } from '../app/lib/company-contracts'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const other = '53536fae-7551-431c-b15e-f0e035a261f9'
const row = {
  id,
  display_name: 'Test',
  luminovia_user_id: null,
  bio_de: null,
  bio_en: null,
  country: '',
  account: {
    id,
    display_name: 'Test',
    luminovia_user_id: null,
    active: true,
    can_assign_roles: true,
    roles: ['lecturer'],
  },
}
const org = {
  id: other,
  name: 'Beispiel',
  archived_at: null,
  time_zone: 'Europe/Berlin',
  country: 'DE',
  city: null,
  industry: null,
  tags: [],
}
const catalog = [
  { role: 'lecturer', assignable: true },
  { role: 'client', assignable: true },
  { role: 'admin', assignable: false },
]
function fixture() {
  const session = { user: { id: actor }, access_token: 'example' } as Session
  const invoke = vi.fn().mockResolvedValue({ data: catalog })
  const responses: Record<string, unknown> = { commission_access: { can_manage_client_memberships: true } }
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    in: vi.fn().mockReturnThis(),
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => ({ data: responses[key] }),
  }))
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
    functions: { invoke },
  } as unknown as SupabaseClient
  const ctx = {
    client,
    session,
    signal: new AbortController().signal,
    permissions: [
      'users.manage',
      'users.roles.manage',
      'organisations.manage',
      'qualifications.verify',
      'contracts.manage',
    ],
    roles: ['management'],
  }
  return { ctx, responses, rpc, invoke }
}
it('edits assignable roles only with the checked snapshot and required company', async () => {
  const { ctx, invoke } = fixture()
  await expect(roleChange(ctx, row, ['admin'], '')).rejects.toThrow('denied')
  await expect(roleChange(ctx, row, ['client'], '')).rejects.toThrow()
  await expect(roleChange(ctx, row, [], '')).rejects.toThrow('denied')
  await expect(roleChange({ ...ctx, permissions: [] }, row, ['lecturer', 'client'], other)).rejects.toThrow(
    'denied',
  )
  expect(invoke.mock.calls.every(([, options]) => options.method === 'GET')).toBe(true)
  await roleChange(ctx, row, ['lecturer', 'client'], other)
  expect(invoke).toHaveBeenLastCalledWith(
    'accounts/v1/users/' + id + '/roles',
    expect.objectContaining({
      method: 'PUT',
      body: { roles: ['lecturer', 'client'], expected_roles: ['lecturer'], organisation_id: other },
    }),
  )
})
it('keeps normalized invitations idempotent and rejects unrecognized confirmation', async () => {
  const { ctx, invoke } = fixture()
  const draft = { name: ' Ada ', email: ' ADA@example.invalid ', role: 'lecturer', organisation: '' }
  invoke.mockResolvedValueOnce({ data: catalog }).mockResolvedValueOnce({ data: { status: 'already_sent' } })
  expect(await invitePerson(ctx, draft, other)).toBe('already_sent')
  expect(invoke).toHaveBeenLastCalledWith(
    'accounts/v1/invitations',
    expect.objectContaining({
      method: 'POST',
      body: {
        email: 'ada@example.invalid',
        display_name: 'Ada',
        role: 'lecturer',
        organisation_id: null,
        idempotency_key: other,
      },
    }),
  )
  await expect(invitePerson(ctx, draft, other)).rejects.toThrow()
})
it('checks current membership permissions on invitations and linking', async () => {
  const { ctx, responses, invoke } = fixture()
  responses.commission_access = { can_manage_client_memberships: false }
  await expect(accountCompanies(ctx)).rejects.toThrow()
  await expect(
    invitePerson(ctx, { email: 'test@example.invalid', name: '', role: 'client', organisation: other }, id),
  ).rejects.toThrow()
  responses.commission_access = { can_manage_client_memberships: true }
  responses.organisation_directory = [{ organisation_id: other }]
  await expect(
    changeLink(ctx, { ...row, account: { ...row.account, roles: ['client'] } }, other, false),
  ).rejects.toThrow('changed')
  expect(invoke.mock.calls.every(([, options]) => options.method === 'GET')).toBe(true)
})
it('attests the exact consented evidence with optimistic version and refuses expired dates', async () => {
  const { ctx, rpc, responses } = fixture()
  const current = {
    user_id: id,
    topic_id: other,
    version: 4,
    verified: false,
    valid_until: null,
    evidence: {
      id: other,
      document_id: id,
      version_id: actor,
      name: 'CV.pdf',
      sha256: 'b'.repeat(64),
      created_at: '2025-01-01T00:00:00Z',
    },
  }
  responses.attest_qualification = { ...current, verified: true, version: 5 }
  await expect(
    attestQualification(ctx, row, current, 'evidence', '2022-01-01T00:00:00Z', actor),
  ).rejects.toThrow('expired')
  expect((await attestQualification(ctx, row, current, 'evidence', '', actor)).verified).toBe(true)
  expect(rpc).toHaveBeenCalledExactlyOnceWith('attest_qualification', {
    p_user_id: id,
    p_topic_id: other,
    p_expected_version: 4,
    p_evidence_id: other,
    p_verified: true,
    p_valid_until: null,
    p_request_id: actor,
  })
})
it('preserves private contact notes and blocks cross-organisation or stale edits', async () => {
  const { ctx, responses, rpc } = fixture()
  const contact = {
    id,
    organisation_id: other,
    name: 'Ada',
    position: null,
    email: null,
    phone: null,
    archived_at: null,
  }
  responses.organisation_directory = [{ ...contact, notes: 'Private' }]
  const initial = await freshFields(ctx, org, contact)
  expect(initial.notes).toBe('Private')
  await expect(freshFields(ctx, { ...org, id }, contact)).rejects.toThrow('denied')
  responses.save_organisation_contact = id
  await saveCompanyFields(ctx, { ...initial, phone: '123' }, initial, org, contact)
  expect(rpc).toHaveBeenLastCalledWith('save_organisation_contact', {
    p_id: id,
    p_organisation_id: other,
    p_payload: { name: 'Ada', phone: '123', position: '', email: '', notes: 'Private', archived: false },
  })
  responses.organisation_directory = [{ ...contact, notes: 'Changed' }]
  await expect(saveCompanyFields(ctx, initial, initial, org, contact)).rejects.toThrow('changed')
})
it('validates company metadata and requires matching saved UUID', async () => {
  const { ctx, responses, rpc } = fixture()
  const data = { ...editFields(), name: 'ABC', tags: 'a, b', notes: 'Review' }
  responses.save_organisation = id
  expect(await saveCompanyFields(ctx, data, editFields())).toBe(id)
  expect(rpc).toHaveBeenLastCalledWith(
    'save_organisation',
    expect.objectContaining({
      p_id: null,
      p_payload: expect.objectContaining({ private_notes: 'Review', tags: ['a', 'b'] }),
    }),
  )
  await expect(saveCompanyFields(ctx, { ...data, time_zone: 'badzone' }, editFields())).rejects.toThrow()
  expect(rpc).toHaveBeenCalledOnce()
})
it('refuses company contract reviews without explicit capability or if validity changed', async () => {
  const { ctx, responses, rpc } = fixture()
  const item = {
    id,
    file_name: 'Test.pdf',
    approved: false,
    active: false,
    valid_until: null,
    created_at: '2026-01-01T00:00:00Z',
  }
  responses.organisation_contracts = { items: [item], has_more: false, can_review: false }
  await expect(reviewContract(ctx, org, item, true, '')).rejects.toThrow('denied')
  responses.organisation_contracts = { items: [item], has_more: false, can_review: true }
  await expect(reviewContract(ctx, org, { ...item, approved: true }, true, '')).rejects.toThrow('changed')
  await reviewContract(ctx, org, item, true, '2030-01-01')
  expect(rpc).toHaveBeenLastCalledWith('review_organisation_contract', {
    p_document_id: id,
    p_organisation_id: other,
    p_approved: true,
    p_valid_until: '2030-01-01',
  })
})
it('rejects membership results containing any third-party company', async () => {
  const { ctx, responses } = fixture()
  responses.organisation_directory = [{ organisation_id: other }]
  responses.client_organisations = [{ id, name: 'Unrelated' }]
  await expect(membershipCompanies(ctx)).rejects.toThrow('company_mismatch')
})
