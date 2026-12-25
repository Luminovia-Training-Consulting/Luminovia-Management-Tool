import { afterEach, expect, it, vi } from 'vitest'
import { evidenceApi } from '../app/lib/profile-evidence'
import { uploadProfileFile } from '../app/lib/profile-upload'
import { clearPortalQueries } from '../app/lib/query-client'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  editableProfile,
  hasProfileDocuments,
  selectExpertise,
  profilePatch,
  readProfile,
  readProfileFiles,
  readQualificationDirectory,
  updateProfile,
  updateProfileDisplayName,
  type Profile,
} from '../app/lib/profile'

const id = '674571dc-aafd-4dcf-b3b5-214788a887ab'
const other = 'd2c99d85-7a8f-42ab-a28f-25862897fc58'
const session = { user: { id }, access_token: 'example' } as Session
const original: Profile = {
  id,
  display_name: 'Ada',
  active: true,
  luminovia_user_id: null,
  bio_de: null,
  bio_en: 'Original',
  phone: null,
  time_zone: 'Europe/Berlin',
}
const fields = editableProfile(original)

function fixture(...pages: unknown[]) {
  const signal = new AbortController().signal
  const headers = vi.fn()
  const rpc = vi.fn<
    (_name: string, _args: unknown) => { setHeader: (key: string, value: string) => unknown }
  >(() => ({
    setHeader: (key: string, value: string) => {
      headers(key, value)
      return { abortSignal: async () => ({ data: pages.shift(), error: null }) }
    },
  }))
  const getSession = vi.fn(async () => ({ data: { session }, error: null }))
  const client = { rpc, auth: { getSession } } as unknown as SupabaseClient
  return { rpc, headers, getSession, client, signal }
}

it('reads only the current active profile and discards private envelope fields', async () => {
  const { client, signal, rpc } = fixture({ ...original, email: 'private@example.invalid' })
  expect(await readProfile(client, session, signal)).toEqual(original)
  expect(rpc).toHaveBeenCalledWith('session_directory', { p_lookup: 'profile', user: id, details: true })
})
it('uses one stable biography while leaving unedited legacy translations untouched', () => {
  expect(fields.biography).toBe('Original')
  expect(editableProfile({ ...original, bio_de: 'Profiltext' }).biography).toBe('Profiltext')
  expect(profilePatch(original, { ...fields, name: ' Ada L. ' })).toEqual({ display_name: 'Ada L.' })
  expect(profilePatch(original, { ...fields, biography: 'Updated' })).toEqual({
    bio_de: 'Updated',
    bio_en: 'Updated',
  })
})
it('pins the mutation to the session and accepts only a matching saved profile', async () => {
  const saved = { ...original, display_name: 'Updated', phone: '123' }
  const { client, signal, rpc, headers } = fixture(
    { ...original, phone: '123' },
    { profile: saved, permissions: ['private'] },
  )
  expect(await updateProfile(client, session, original, { ...fields, name: 'Updated' }, signal)).toEqual(
    saved,
  )
  expect(rpc.mock.calls[1]).toEqual(['save_account_profile', { p_payload: { display_name: 'Updated' } }])
  expect(headers.mock.calls[1]).toEqual(['Authorization', 'Bearer example'])
})
it.each([{ display_name: 'Changed' }, { id: other }, { active: false }])(
  'prevents stale or unauthorized writes when the live profile changed %o',
  async (change) => {
    const { client, signal, rpc } = fixture({ ...original, ...change })
    await expect(
      updateProfile(client, session, original, { ...fields, name: 'Updated' }, signal),
    ).rejects.toThrow()
    expect(rpc).toHaveBeenCalledOnce()
  },
)
it('never saves an edited biography over an intervening change to its second legacy field', async () => {
  const { client, signal, rpc } = fixture({ ...original, bio_en: 'Edited' })
  await expect(
    updateProfile(client, session, original, { ...fields, biography: 'Updated' }, signal),
  ).rejects.toThrow('profile_conflict')
  expect(rpc).toHaveBeenCalledOnce()
})
it('rejects a wrong actor or stale value on save confirmation', async () => {
  for (const profile of [original, { ...original, id: other, display_name: 'Updated' }]) {
    const { client, signal } = fixture(original, { profile })
    await expect(
      updateProfile(client, session, original, { ...fields, name: 'Updated' }, signal),
    ).rejects.toThrow()
  }
})
it('keeps all assigned qualifications and marks archived topics', async () => {
  const topics = Array.from({ length: 7 }, (_, i) => ({
    id: 'c5337ac1-f08a-4fb9-9879-00000000000' + i,
    label_de: 'Thema ' + i,
    label_en: '',
    archived_at: i === 6 ? '2025-01-01T00:00:00Z' : null,
  }))
  const rows = topics.map((t) => ({ user_id: id, topic_id: t.id, verified: true, valid_until: null }))
  const { client, signal } = fixture(['lecturer'], rows, topics)
  const { rows: result, options } = await readQualificationDirectory(client, session, signal)
  expect(options).toEqual([])
  expect(result).toHaveLength(7)
  expect(result[6]).toMatchObject({ title: 'Thema 6', archived: true, verified: true })
})
it('does not request private lecturer qualifications for a client account', async () => {
  const { client, signal, rpc } = fixture(['client'])
  expect(await readQualificationDirectory(client, session, signal)).toEqual({ rows: [], options: [] })
  expect(rpc).toHaveBeenCalledOnce()
})
const cv = {
  id: other,
  owner_id: id,
  kind: 'cv',
  scope: 'personal',
  original_name: 'cv.pdf',
  created_at: '2025-01-01T00:00:00.123456Z',
  current_version_id: other,
  deleted_at: null,
  status: 'clean',
}
it.each([
  { owner_id: other },
  { scope: 'room' },
  { kind: 'certificate' },
  { deleted_at: '2025-01-02T00:00:00Z' },
])('never displays mismatched documents %o', async (change) => {
  const { client, signal } = fixture([{ ...cv, ...change }])
  await expect(readProfileFiles(client, session, 'cv', signal)).rejects.toThrow()
})
it('preserves microseconds at the document page boundary', async () => {
  const first = Array.from({ length: 250 }, (_, i) => ({
    ...cv,
    id: 'c5337ac1-f08a-4fb9-9879-' + String(500 - i).padStart(12, '0'),
  }))
  const { client, signal, rpc } = fixture(first, [{ ...cv, created_at: '2025-01-01T00:00:00.123455Z' }])
  expect(await readProfileFiles(client, session, 'cv', signal)).toHaveLength(251)
  expect(rpc.mock.calls[1]).toEqual([
    'document_index',
    { p_lookup: 'page', owner: id, kind: 'cv', before_at: cv.created_at, before_id: first[249]?.id },
  ])
})

afterEach(() => {
  clearPortalQueries()
  vi.unstubAllGlobals()
})

it('limits personal files to operational accounts', () => {
  expect(hasProfileDocuments(['guest', 'participant'])).toBe(false)
  expect(hasProfileDocuments(['lecturer', 'participant'])).toBe(true)
})
it('offers only active unselected topics and sends no verification flags', async () => {
  const topic = { id: other, label_de: 'Aktiv', label_en: '', archived_at: null }
  const { client, signal, rpc } = fixture(
    ['lecturer'],
    [],
    [{ ...topic, id, archived_at: '2025-01-01' }, topic],
    null,
  )
  expect((await readQualificationDirectory(client, session, signal)).options).toEqual([
    { id: other, title: 'Aktiv' },
  ])
  await selectExpertise(client, session, other, true, signal)
  expect(rpc.mock.calls.at(-1)).toEqual(['save_own_expertise', { p_topic_id: other, p_selected: true }])
})
const proof = {
  id,
  version_id: other,
  document_id: id,
  name: 'Test.pdf',
  sha256: 'b'.repeat(64),
  created_at: cv.created_at,
}
const certificate = { ...proof, version: 2 }
const current = {
  user_id: id,
  topic_id: other,
  version: 7,
  verified: false,
  valid_until: null,
  evidence: null,
}
it('binds and withdraws a single version using the review revision and request ID', async () => {
  const bound = { ...current, evidence: proof, version: 8 }
  const { client, signal, rpc } = fixture(current, bound, { ...current, version: 9 })
  const api = evidenceApi(client, session, signal)
  const result = await api.save(await api.read(other), certificate, id)
  expect(result).toEqual(bound)
  expect(rpc.mock.calls[1]).toEqual([
    'save_qualification_evidence',
    { p_topic_id: other, p_version_id: other, p_expected_version: 7, p_request_id: id },
  ])
  expect((await api.save(result, null, other)).evidence).toBeNull()
  expect(rpc.mock.calls[2]).toEqual([
    'save_qualification_evidence',
    { p_topic_id: other, p_version_id: null, p_expected_version: 8, p_request_id: other },
  ])
})
it('rejects a foreign review, mismatched digest or stale revision', async () => {
  const { client, signal } = fixture(
    { ...current, user_id: other },
    { ...current, version: 8, evidence: { ...proof, sha256: 'a'.repeat(64) } },
    { ...current, evidence: proof },
  )
  const api = evidenceApi(client, session, signal)
  await expect(api.read(other)).rejects.toThrow('profile_actor')
  await expect(api.save(current, certificate, id)).rejects.toThrow('profile_unconfirmed')
  await expect(api.save(current, certificate, id)).rejects.toThrow('profile_unconfirmed')
})
it('validates version-keyed certificate cursors with PostgreSQL precision', async () => {
  const cursor = { at: cv.created_at, id: other }
  const page = { items: [certificate], has_more: true, next_cursor: cursor }
  const { client, signal, rpc } = fixture(
    page,
    {
      items: [{ ...certificate, version_id: id, created_at: '2025-01-01T00:00:00.123455Z' }],
      has_more: false,
      next_cursor: null,
    },
    { ...page, next_cursor: { ...cursor, id } },
    page,
  )
  const api = evidenceApi(client, session, signal)
  expect((await api.list()).next_cursor).toEqual(cursor)
  await api.list(cursor)
  expect(rpc.mock.calls[1]).toEqual([
    'own_qualification_certificates',
    { p_before_at: cursor.at, p_before_id: other, p_limit: 20, p_search: '' },
  ])
  await expect(api.list()).rejects.toThrow('profile_cursor')
  await expect(api.list(cursor)).rejects.toThrow('profile_cursor')
})
const config = { supabaseUrl: 'https://example.invalid/api', supabasePublishableKey: 'example' }
it.each(['cv', 'certificate'] as const)(
  'uploads only a personal %s and checks the response identity',
  async (kind) => {
    const { client, signal } = fixture()
    const file = new File(['pdf'], 'Test.pdf', { type: 'application/pdf' })
    const send = vi.fn<(url: URL, init: RequestInit) => Promise<Response>>(async () =>
      Response.json({ document: { ...cv, kind } }),
    )
    vi.stubGlobal('fetch', send)
    await uploadProfileFile(client, session, config, kind, file, id, signal)
    const [url, init] = send.mock.calls[0]!
    expect(String(url)).toBe('https://example.invalid/api/functions/v1/files')
    expect(init.headers).toMatchObject({ Authorization: 'Bearer example' })
    const form = init.body as FormData
    expect([form.get('client_id'), form.get('kind'), form.get('scope'), form.has('owner_id')]).toEqual([
      id,
      kind,
      'personal',
      false,
    ])
  },
)
it.each([
  { owner_id: other },
  { status: 'quarantined' },
  { current_version_id: null },
  { kind: 'certificate' },
  { scope: 'room' },
])('never accepts a mismatched upload receipt %o', async (change) => {
  const { client, signal } = fixture()
  vi.stubGlobal(
    'fetch',
    vi.fn(async () => Response.json({ document: { ...cv, ...change } })),
  )
  await expect(
    uploadProfileFile(client, session, config, 'cv', new File(['pdf'], 'Test.pdf'), id, signal),
  ).rejects.toThrow()
})
it('does not send bytes or link evidence after an account switch', async () => {
  const { client, signal, rpc, getSession } = fixture()
  getSession.mockResolvedValue({ data: { session: { ...session, access_token: 'changed' } }, error: null })
  const send = vi.fn()
  vi.stubGlobal('fetch', send)
  await expect(
    uploadProfileFile(client, session, config, 'cv', new File(['pdf'], 'Test.pdf'), id, signal),
  ).rejects.toThrow('session_changed')
  await expect(evidenceApi(client, session, signal).save(current, certificate, id)).rejects.toThrow(
    'session_changed',
  )
  expect(send).not.toHaveBeenCalled()
  expect(rpc).not.toHaveBeenCalled()
})

it('saves display name via save_profile_display_name for guest and participant-only accounts', async () => {
  const { client, signal, rpc, headers } = fixture('Ada Lovelace')
  await expect(updateProfileDisplayName(client, session, '  Ada Lovelace  ', signal)).resolves.toBe(
    'Ada Lovelace',
  )
  expect(rpc).toHaveBeenCalledWith('save_profile_display_name', { p_display_name: 'Ada Lovelace' })
  expect(headers).toHaveBeenCalledWith('Authorization', 'Bearer example')

  await expect(updateProfileDisplayName(client, session, '   ', signal)).rejects.toThrow('profile_invalid')
  await expect(updateProfileDisplayName(client, session, 'a'.repeat(121), signal)).rejects.toThrow(
    'profile_invalid',
  )
  const mismatch = fixture('Other Name')
  await expect(
    updateProfileDisplayName(mismatch.client, session, 'Ada Lovelace', mismatch.signal),
  ).rejects.toThrow('profile_unconfirmed')
})
