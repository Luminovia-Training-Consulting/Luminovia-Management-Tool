import { afterEach, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { peopleAccess } from '../app/lib/people-directory'
import { changeActivation, activationAllowed, managedReview } from '../app/lib/people-details'
import { downloadQualification } from '../app/lib/document-download'
import {
  companyLecturers,
  companyFeedback,
  personDetails,
  delegatedUpload,
  managedFiles,
  evidenceAllowed,
  certificateAllowed,
} from '../app/lib/people-details'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const permissions = ['users.manage', 'qualifications.verify', 'users.roles.manage', 'contracts.read']
const lecturer = { id, display_name: 'Test' }
const account = {
  ...lecturer,
  active: true,
  luminovia_user_id: null,
  roles: ['lecturer'],
  can_assign_roles: true,
}
const row = { ...account, account, bio_de: null, bio_en: null, country: '' }
const session = { user: { id: actor }, access_token: 'test' } as Session
function setup(data: unknown, roles = ['management']) {
  const req = {
    setHeader: vi.fn().mockReturnThis(),
    select: vi.fn().mockReturnThis(),
    eq: vi.fn().mockReturnThis(),
    limit: vi.fn().mockReturnThis(),
    abortSignal: vi.fn().mockResolvedValue({ data }),
  }
  const rpc = vi.fn(() => req)
  const client = {
    rpc,
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
  } as unknown as SupabaseClient
  return { ctx: { client, session, roles, permissions, signal: new AbortController().signal }, rpc, req }
}
afterEach(() => vi.unstubAllGlobals())
it('rejects review responses targeting another profile or qualification', async () => {
  const { ctx } = setup({
    user_id: actor,
    topic_id: id,
    version: 2,
    evidence: null,
    verified: false,
    valid_until: null,
  })
  await expect(managedReview(ctx, row, id)).rejects.toThrow('person_mismatch')
})
it('uses only the granted evidence ID and refuses mismatched bytes without a generic document lookup', async () => {
  const { ctx, rpc } = setup(null)
  const config = { supabaseUrl: 'https://example.invalid', supabasePublishableKey: 'example' }
  const request = vi.fn().mockResolvedValue(new Response('wrong file'))
  vi.stubGlobal('fetch', request)
  await expect(
    downloadQualification({ ...ctx, config, evidenceId: id, sha256: 'a'.repeat(64), name: 'Example.pdf' }),
  ).rejects.toThrow('DOCUMENT_MISMATCH')
  expect(JSON.parse(request.mock.calls[0]![1].body)).toEqual({
    action: 'qualification_evidence_download',
    evidence_id: id,
  })
  expect(rpc).not.toHaveBeenCalled()
})
it('rechecks the actor, active status and exact account before activation changes', async () => {
  const { ctx, rpc } = setup(null)
  const person = { ...row, account: { ...account, can_change_active: true } }
  const invoke = vi.fn()
  Object.assign(ctx.client, { functions: { invoke } })
  expect(activationAllowed(ctx, person)).toBe(true)
  expect(activationAllowed(ctx, { ...person, id: actor })).toBe(false)
  expect(activationAllowed({ ...ctx, roles: ['lecturer'] }, person)).toBe(false)
  for (const change of [{ active: false }, { can_change_active: false }]) {
    invoke.mockResolvedValueOnce({
      data: { items: [{ ...person.account, ...change }], total: 1, limit: 25, offset: 0 },
    })
    await expect(changeActivation(ctx, person)).rejects.toThrow('changed')
  }
  expect(rpc).not.toHaveBeenCalled()
  invoke.mockResolvedValueOnce({
    data: {
      items: [{ ...person.account, display_name: 'Neuer Name', roles: ['lecturer', 'participant'] }],
      total: 1,
      limit: 25,
      offset: 0,
    },
  })
  await changeActivation(ctx, person)
  expect(rpc).toHaveBeenCalledExactlyOnceWith('set_user_active', { p_user_id: id, p_active: false })
})
it('separates company feedback, booked views, management and ordinary lecturer grants', () => {
  expect(peopleAccess(['client'], permissions, null)).toMatchObject({
    feedback: true,
    inspect: false,
    accounts: false,
    evidence: false,
    resend: false,
  })
  expect(peopleAccess(['client'], permissions, 'booked').feedback).toBe(false)
  expect(peopleAccess(['client', 'lecturer'], permissions, null).feedback).toBe(false)
  expect(peopleAccess(['client', 'admin'], permissions, 'feedback')).toMatchObject({
    feedback: true,
    accounts: true,
    inspect: true,
  })
  expect(peopleAccess(['management'], ['users.manage'], null)).toMatchObject({
    inspect: false,
    accounts: true,
    evidence: false,
    resend: false,
  })
})
it('uses the server cursor despite display sorting and refuses unrelated cursors', async () => {
  const items = [lecturer, { ...lecturer, id: actor }]
  const { ctx } = setup({ lecturers: items, next: id }, ['client'])
  expect((await companyLecturers(ctx, '', null)).next).toBe(id)
  await expect(companyLecturers(ctx, '', id)).rejects.toThrow('invalid_cursor')
  await expect(companyLecturers({ ...ctx, roles: ['admin'] }, '', null)).rejects.toThrow('denied')
})
it('never joins private document information into company feedback', async () => {
  const { ctx, rpc } = setup(
    {
      lecturer: { ...lecturer, teaching_minutes: 45, cv: 'private' },
      reviews: [{ id, score: 4, rater_role: 'learner', comment: 'private' }],
      qualifications: [],
      next: null,
    },
    ['client'],
  )
  expect(JSON.stringify(await companyFeedback(ctx, id, null))).not.toContain('private')
  expect(rpc).toHaveBeenCalledExactlyOnceWith('company_lecturer_feedback', {
    p_user_id: id,
    p_search: '',
    p_after: null,
  })
  await expect(companyFeedback(ctx, actor, null)).rejects.toThrow('person_mismatch')
})
it('accepts a CV only on the exact profile', async () => {
  const cv = { id, current_version_id: actor, name: 'CV.pdf' }
  const { ctx } = setup({
    id,
    languages: [],
    country: 'DE',
    teaching_minutes: null,
    teaching_experience: '',
    topics: [],
    cv,
  })
  expect((await personDetails(ctx, id)).cv).toEqual(cv)
  await expect(personDetails(ctx, actor)).rejects.toThrow('person_mismatch')
})
it('keeps CV and certificate grants separate and protects management peers', async () => {
  const { ctx, rpc } = setup([])
  expect(evidenceAllowed(ctx, row)).toBe(true)
  expect(evidenceAllowed(ctx, { ...row, account: { ...account, active: false } })).toBe(false)
  expect(evidenceAllowed(ctx, { ...row, id: actor })).toBe(false)
  const restricted = { ...ctx, permissions: ['users.manage', 'qualifications.verify'] }
  expect(certificateAllowed(restricted, row)).toBe(false)
  const peer = { ...row, account: { ...account, roles: ['management', 'lecturer'] } }
  expect(certificateAllowed(ctx, peer)).toBe(false)
  expect(certificateAllowed({ ...ctx, roles: ['admin'] }, peer)).toBe(true)
  await expect(managedFiles(restricted, row, 'certificate')).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  expect(await managedFiles(restricted, row, 'cv')).toEqual([])
  expect(rpc).toHaveBeenCalledWith('document_index', expect.objectContaining({ owner: id, kind: 'cv' }))
})
it('checks an eligible lecturer immediately before upload and binds the receipt to that owner', async () => {
  const { ctx, req } = setup([{ id }])
  const config = { supabaseUrl: 'https://example.invalid', supabasePublishableKey: 'example' }
  const file = new File(['pdf'], 'CV.pdf')
  const document = {
    id,
    current_version_id: actor,
    status: 'clean',
    kind: 'cv',
    scope: 'personal',
    owner_id: id,
  }
  const send = vi.fn<(url: URL, init: RequestInit) => Promise<Response>>(async () =>
    Response.json({ document }),
  )
  vi.stubGlobal('fetch', send)
  await delegatedUpload(ctx, row, 'cv', file, actor, config)
  expect(req.eq).toHaveBeenCalledWith('id', id)
  expect((send.mock.calls[0]![1].body as FormData).get('owner_id')).toBe(id)
  document.owner_id = actor
  await expect(delegatedUpload(ctx, row, 'cv', file, actor, config)).rejects.toThrow()
  req.abortSignal.mockResolvedValueOnce({ data: [{ id: actor }] })
  await expect(delegatedUpload(ctx, row, 'cv', file, actor, config)).rejects.toThrow('denied')
  expect(send).toHaveBeenCalledTimes(2)
})
