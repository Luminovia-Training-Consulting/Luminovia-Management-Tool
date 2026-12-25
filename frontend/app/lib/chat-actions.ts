import { z } from 'zod'
import type { ChatMessage, ChatRoom } from './chat-history'
import { safeRandomUuid } from './random-uuid'

const uuid = z.uuid()
export type ChatAttachment = { id: string; roomId: string; name: string }
export type ChatAction = 'upload' | 'send' | 'archive' | 'read' | 'download' | 'pin' | 'mute'
export type ChatRetry = { signature: string; clientId: string }

export function mentionIds(ids: string[]) {
  const result = z.array(uuid).max(20).parse(ids).sort()
  if (new Set(result).size !== result.length) throw new Error('CHAT_MENTION_DUPLICATE')
  return result
}
export function textRequest(
  room: string,
  value: string,
  reply?: ChatMessage,
  previous?: ChatRetry,
  attachment?: ChatAttachment,
  mentions: string[] = [],
) {
  const body = value.trim()
  if (attachment && attachment.roomId !== room) throw new Error('CHAT_ATTACHMENT_ROOM')
  const documentId = attachment ? uuid.parse(attachment.id) : null
  if ((!body && !documentId) || value.length > 8000 || value.includes('\0'))
    throw new Error('CHAT_INVALID_TEXT')
  if (reply && (reply.room_id !== room || reply.deleted_at)) throw new Error('CHAT_INVALID_REPLY')
  const ids = mentionIds(mentions)
  const signature = JSON.stringify([room, body, reply?.id, documentId, ids])
  const retry = previous?.signature === signature ? previous : { signature, clientId: safeRandomUuid() }
  const args = {
    p_room_id: uuid.parse(room),
    p_body: body,
    p_client_id: retry.clientId,
    p_document_id: documentId,
    p_mention_ids: ids,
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

export function preferenceRequest(type: 'pin' | 'mute', room: ChatRoom) {
  const p_room_id = uuid.parse(room.id)
  if (type === 'pin') return { name: 'set_chat_pin', args: { p_room_id, p_pinned: !room.pinned } }
  // A null position and a non-null mute flag leave the reader's cursor unchanged.
  return { name: 'mark_chat_read', args: { p_room_id, p_message_id: null, p_muted: !room.muted } }
}

export function readRequest(room: ChatRoom, latest?: ChatMessage) {
  const args = { p_room_id: room.id }
  if (!room.unread) return { name: 'mark_chat_unread', args }
  if (!latest && !room.unread_count) return { name: 'clear_chat_manual_unread', args }
  if (!latest || latest.room_id !== room.id) throw new Error('CHAT_READ_POSITION')
  return { name: 'mark_chat_read', args: { ...args, p_message_id: latest.id, p_muted: null } }
}
