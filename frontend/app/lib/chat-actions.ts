import { z } from 'zod'
import type { ChatMessage, ChatRoom } from './chat-history'

const uuid = z.uuid()
export type ChatAction = 'send' | 'archive' | 'read' | 'download'
export type ChatRetry = { signature: string; clientId: string }

export function textRequest(room: string, value: string, reply?: ChatMessage, previous?: ChatRetry) {
  const body = value.trim()
  if (!body || value.length > 8000 || value.includes('\0')) throw new Error('CHAT_INVALID_TEXT')
  if (reply && (reply.room_id !== room || reply.deleted_at)) throw new Error('CHAT_INVALID_REPLY')
  const signature = JSON.stringify([room, body, reply?.id])
  const retry = previous?.signature === signature ? previous : { signature, clientId: crypto.randomUUID() }
  const args = {
    p_room_id: uuid.parse(room),
    p_body: body,
    p_client_id: retry.clientId,
    p_document_id: null,
    p_mention_ids: [] as string[],
    ...(reply && { p_reply_to_id: uuid.parse(reply.id) }),
  }
  return { name: reply ? 'send_chat_reply' : 'send_message_with_mentions', args, retry }
}

export function messageReceipt(data: unknown) {
  return uuid.parse(data)
}

export function archiveRequest(room: ChatRoom) {
  if (room.kind !== 'dm' && room.kind !== 'topic') throw new Error('CHAT_ARCHIVE_UNAVAILABLE')
  return { name: 'set_chat_personal_archive', args: { p_room_id: room.id, p_archived: !room.archived } }
}

export function readRequest(room: ChatRoom, latest?: ChatMessage) {
  const args = { p_room_id: room.id }
  if (!room.unread) return { name: 'mark_chat_unread', args }
  if (!latest && !room.unread_count) return { name: 'clear_chat_manual_unread', args }
  if (!latest || latest.room_id !== room.id) throw new Error('CHAT_READ_POSITION')
  return { name: 'mark_chat_read', args: { ...args, p_message_id: latest.id, p_muted: null } }
}
