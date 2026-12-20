import { afterEach, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { downloadDocument } from '../app/lib/document-download'

afterEach(() => vi.unstubAllGlobals())

function fixture() {
  const ownerId = 'be672220-50b6-404b-9710-df92d2e8c95c'
  const documentId = '045360e7-cb22-42d2-8d55-11fc4d8745f3'
  const expectedVersionId = 'e3cc3733-ec50-44cd-878f-cd9ee7d02c6d'
  const session = { user: { id: ownerId }, access_token: 'fixture' } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const file = {
    id: documentId,
    owner_id: ownerId,
    current_version_id: expectedVersionId,
    original_name: 'Beispiel.txt',
    room_id: null,
    status: 'clean',
    deleted_at: null,
    size_bytes: 3,
  }
  const rpc = vi.fn(() => ({
    setHeader: () => ({ abortSignal: () => Promise.resolve({ data: [file], error: null }) }),
  }))
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  const config = { supabaseUrl: 'https://portal.example.invalid/backend/', supabasePublishableKey: 'fixture' }
  const request = vi.fn().mockResolvedValue(new Response('abc'))
  vi.stubGlobal('fetch', request)
  return {
    request,
    getSession,
    rpc,
    options: {
      client,
      config,
      documentId,
      ownerId,
      expectedVersionId,
      session,
      signal: new AbortController().signal,
    },
  }
}

it('rejects account changes before document selection and does not request bytes', async () => {
  const { request, getSession, rpc, options } = fixture()
  getSession.mockResolvedValueOnce({ data: { session: null } })
  await expect(downloadDocument(options)).rejects.toThrow('DOCUMENT_SESSION_CHANGED')
  expect(rpc).not.toHaveBeenCalled()
  expect(request).not.toHaveBeenCalled()
})

it('pins the exact clean version, refuses redirects and checks the session again after reading bytes', async () => {
  const { request, getSession, options } = fixture()
  getSession
    .mockResolvedValueOnce({ data: { session: options.session } })
    .mockResolvedValueOnce({ data: { session: null } })
  await expect(downloadDocument(options)).rejects.toThrow('DOCUMENT_SESSION_CHANGED')
  const [url, init] = request.mock.calls[0]!
  expect(String(url)).toBe('https://portal.example.invalid/backend/functions/v1/files')
  expect(init).toMatchObject({ method: 'POST', cache: 'no-store', credentials: 'omit', redirect: 'error' })
  expect(JSON.parse(init.body)).toEqual({
    action: 'download',
    id: options.documentId,
    version_id: options.expectedVersionId,
  })
})

it('rejects size mismatches before creating a browser download', async () => {
  const { request, options } = fixture()
  request.mockResolvedValueOnce(new Response('abcd'))
  await expect(downloadDocument(options)).rejects.toThrow('DOCUMENT_SIZE')
  request.mockResolvedValueOnce(new Response('a'))
  await expect(downloadDocument(options)).rejects.toThrow('DOCUMENT_SIZE')
})
