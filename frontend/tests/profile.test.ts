import { expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  editableProfile,
  profilePatch,
  readProfile,
  readProfileFiles,
  readQualifications,
  updateProfile,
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
  const result = await readQualifications(client, session, signal)
  expect(result).toHaveLength(7)
  expect(result[6]).toMatchObject({ title: 'Thema 6', archived: true, verified: true })
})
it('does not request private lecturer qualifications for a client account', async () => {
  const { client, signal, rpc } = fixture(['client'])
  expect(await readQualifications(client, session, signal)).toEqual([])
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
