import { describe, expect, it } from 'vitest'
import { archiveRequest, messageReceipt, readRequest, textRequest } from '../app/lib/chat-actions'
import { chatRooms, type ChatMessage } from '../app/lib/chat-history'
import { cleanDocument, downloadName } from '../app/lib/document-download'

const id = '045360e7-cb22-42d2-8d55-11fc4d8745f3'
const other = 'be672220-50b6-404b-9710-df92d2e8c95c'
const [room] = chatRooms(
  [
    {
      id,
      kind: 'dm',
      title: 'Support',
      unread_count: 0,
      manual_unread: false,
      personal_deleted: false,
      last_message_at: null,
      last_message_preview: null,
      muted: false,
    },
  ],
  [],
)
const message: ChatMessage = {
  id: other,
  room_id: id,
  sender_id: other,
  sender_name: 'Support',
  body: 'Hallo',
  created_at: '2026-04-04T10:00:00Z',
  document_id: null,
  edited_at: null,
  deleted_at: null,
  reactions: [],
}

describe('Chataktionen ohne Netzwerk', () => {
  it('uses the same client id only for a retry of the same room, text and response', () => {
    const sent = textRequest(id, ' Hallo ')
    expect(sent.name).toBe('send_message_with_mentions')
    expect(sent.args).toEqual({
      p_room_id: id,
      p_body: 'Hallo',
      p_document_id: null,
      p_client_id: sent.retry.clientId,
      p_mention_ids: [],
    })
    expect(textRequest(id, 'Hallo', undefined, sent.retry).retry).toBe(sent.retry)
    const reply = textRequest(id, 'Hallo', message, sent.retry)
    expect(reply.name).toBe('send_chat_reply')
    expect(reply.args.p_reply_to_id).toBe(other)
    expect(reply.retry.clientId).not.toBe(sent.retry.clientId)
    expect(textRequest(other, 'Hallo', undefined, sent.retry).retry).not.toBe(sent.retry)
    expect(textRequest(id, 'Neu', undefined, sent.retry).retry).not.toBe(sent.retry)
    expect(messageReceipt(id)).toBe(id)
    expect(() => messageReceipt(null)).toThrow()
  })

  it('refuses empty, overlong and invalid reply bodies', () => {
    for (const body of [' ', 'a'.repeat(8001), 'a\0b']) expect(() => textRequest(id, body)).toThrow()
    expect(() => textRequest(id, 'Hallo', { ...message, room_id: other })).toThrow()
    expect(() => textRequest(id, 'Hallo', { ...message, deleted_at: message.created_at })).toThrow()
  })

  it('marks only visible messages and restricts archive to DM or topic rooms', () => {
    expect(readRequest(room!).name).toBe('mark_chat_unread')
    const marked = { ...room!, unread: true }
    expect(readRequest(marked).name).toBe('clear_chat_manual_unread')
    expect(readRequest(marked, message)).toEqual({
      name: 'mark_chat_read',
      args: { p_room_id: id, p_message_id: other, p_muted: null },
    })
    expect(() => readRequest({ ...marked, unread_count: 2 })).toThrow()
    expect(() => readRequest(marked, { ...message, room_id: other })).toThrow()
    expect(archiveRequest(room!).args).toEqual({ p_room_id: id, p_archived: true })
    expect(archiveRequest({ ...room!, archived: true, kind: 'topic' }).args.p_archived).toBe(false)
    expect(() => archiveRequest({ ...room!, kind: 'participant_course' })).toThrow()
  })

  it('pins room, document, optional owner and version and rejects unclean or unsafe files', () => {
    const file = {
      id,
      room_id: other,
      owner_id: other,
      current_version_id: other,
      original_name: 'Datei.pdf',
      status: 'clean',
      deleted_at: null,
      size_bytes: 10,
    }
    expect(cleanDocument([file], id, other, other, other)).toEqual(file)
    expect(() => cleanDocument([file], other)).toThrow()
    expect(() => cleanDocument([file], id, id)).toThrow()
    expect(() => cleanDocument([file], id, other, id)).toThrow()
    expect(() => cleanDocument([file], id, other, other, id)).toThrow()
    for (const change of [
      { status: 'pending' },
      { deleted_at: message.created_at },
      { current_version_id: null },
      { size_bytes: 200_000_000 },
    ])
      expect(() => cleanDocument([{ ...file, ...change }], id)).toThrow()
    expect(downloadName('../ordner/Datei.pdf')).toBe('Datei.pdf')
    expect(downloadName('bericht.pdf.exe')).toBe('Dokument.bin')
  })
})
