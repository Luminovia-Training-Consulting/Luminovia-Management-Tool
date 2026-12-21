import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, it, vi, expect } from 'vitest'
import { uploadDocument } from '../app/lib/document-upload'
import { textRequest } from '../app/lib/chat-actions'

const room = '8e3e2681-95a8-459b-8173-3ad83903e868'
const actor = 'ddfe2f45-f939-4da5-8e37-63d5460c059f'
const id = 'ad38f68b-1598-43b6-9e31-42b988086cf6'
const session = { user: { id: actor }, access_token: 'test' } as Session
const client = { auth: { getSession: async () => ({ data: { session } }) } } as unknown as SupabaseClient
const config = { supabaseUrl: 'https://example.invalid', supabasePublishableKey: 'example' }
const document = {
  id,
  current_version_id: crypto.randomUUID(),
  owner_id: actor,
  room_id: room,
  scope: 'room',
  kind: 'chat',
  status: 'clean',
}
function upload() {
  return uploadDocument(
    client,
    session,
    config,
    { scope: 'room', kind: 'chat', roomId: room },
    new File(['test'], 'test.txt'),
    id,
    new AbortController().signal,
  )
}
afterEach(() => vi.unstubAllGlobals())

it('uploads message-only files to the selected room without sending a message', async () => {
  const fetch = vi.fn<(url: URL, init: RequestInit) => Promise<Response>>(async () =>
    Response.json({ document }),
  )
  vi.stubGlobal('fetch', fetch)
  await expect(upload()).resolves.toMatchObject({ id, room_id: room })
  expect(fetch).toHaveBeenCalledOnce()
  const [url, options] = fetch.mock.calls[0]!
  expect(url.pathname).toBe('/functions/v1/files')
  expect(options).toMatchObject({ credentials: 'omit', redirect: 'error', method: 'POST' })
  expect(Object.fromEntries(options.body as FormData)).toMatchObject({
    scope: 'room',
    kind: 'chat',
    room_id: room,
    message_only: 'true',
    client_id: id,
  })
})
it('refuses unapproved or mismatched attachments', async () => {
  for (const patch of [
    { status: 'pending' },
    { owner_id: room },
    { room_id: actor },
    { scope: 'personal' },
    { kind: 'certificate' },
  ]) {
    vi.stubGlobal('fetch', async () => Response.json({ document: { ...document, ...patch } }))
    await expect(upload()).rejects.toThrow()
  }
})
it('binds retries to the attachment and allows empty text only with a valid document', () => {
  const file = { id, roomId: room, name: 'test.txt' }
  const first = textRequest(room, '', undefined, undefined, file)
  expect(first.args).toMatchObject({ p_body: '', p_document_id: id })
  expect(textRequest(room, '', undefined, first.retry, file).args).toEqual(first.args)
  expect(textRequest(room, '', undefined, first.retry, { ...file, id: actor }).retry.clientId).not.toBe(
    first.retry.clientId,
  )
  expect(() => textRequest(actor, '', undefined, undefined, file)).toThrow('CHAT_ATTACHMENT_ROOM')
})
