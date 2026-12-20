import { z } from 'zod'

export type ChatError = 'denied' | 'unavailable'
export function chatError(error: unknown): ChatError {
  const code = error && typeof error === 'object' && 'code' in error ? error.code : null
  return code === '42501' || code === 'PT403' || code === 'PT401' ? 'denied' : 'unavailable'
}

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })
export const chatKinds = {
  general: 'Allgemein',
  dm: 'Direktnachricht',
  topic: 'Themenraum',
  lecturer_course: 'Kurs · Lehrkräfte',
  participant_course: 'Kurs · Teilnehmende',
} as const

const room = z.object({
  id,
  kind: z.enum(['general', 'dm', 'topic', 'lecturer_course', 'participant_course']),
  title: z.string(),
  unread_count: z.number().int().nonnegative(),
  manual_unread: z.boolean(),
  personal_deleted: z.boolean(),
  last_message_at: instant.nullable(),
  last_message_preview: z.string().nullable(),
  muted: z.boolean(),
})

export function chatRooms(data: unknown, archives: unknown) {
  const archived = new Set(z.array(id).parse(archives))
  const seen = new Set<string>()
  return z
    .array(room)
    .parse(data)
    .filter((item) => {
      if (seen.has(item.id)) throw new Error('CHAT_ROOM_DUPLICATE')
      seen.add(item.id)
      return !item.personal_deleted
    })
    .map((item) => {
      const title = item.kind === 'general' ? chatKinds.general : item.title.trim() || chatKinds[item.kind]
      return {
        ...item,
        title,
        archived: archived.has(item.id),
        unread: item.manual_unread || item.unread_count > 0,
        search: (title + ' ' + chatKinds[item.kind]).toLowerCase(),
      }
    })
}
export type ChatRoom = ReturnType<typeof chatRooms>[number]

export function filterRooms(rooms: ChatRoom[], term: string, archived: boolean, unread: boolean) {
  const needle = term.trim().toLowerCase()
  return rooms.filter(
    (item) => item.archived === archived && (!unread || item.unread) && item.search.includes(needle),
  )
}

export const historySize = 40
const message = z.object({
  id,
  room_id: id,
  sender_id: id,
  sender_name: z.string(),
  body: z.string(),
  created_at: instant,
  edited_at: instant.nullable(),
  deleted_at: instant.nullable(),
  document_id: id.nullable(),
  reply: z.object({ id, sender_name: z.string(), body: z.string() }).nullish(),
  reactions: z.array(z.object({ emoji: z.string(), count: z.number().int().positive() })),
})
export type ChatMessage = z.infer<typeof message>
type Cursor = Pick<ChatMessage, 'created_at' | 'id' | 'room_id'>

export function chatRequest(roomId: string, before?: Cursor) {
  if (before && before.room_id !== roomId) throw new Error('CHAT_CURSOR_ROOM')
  return {
    p_room_id: id.parse(roomId),
    p_before_at: before?.created_at ?? null,
    p_before_id: before?.id ?? null,
    p_search: '',
  }
}

// Keep the full fractional timestamp returned by Rust for equal-millisecond messages.
function timeKey(at: string) {
  const fractions = at.match(/\.(\d+)/)?.[1] ?? ''
  return BigInt(Date.parse(at)) * 1_000n + BigInt(fractions.padEnd(6, '0').slice(3, 6))
}

export function chatPage(data: unknown, roomId: string, before?: Cursor) {
  const page = z.array(message).max(historySize).parse(data)
  let previous = before
  const seen = new Set<string>()
  for (const item of page) {
    if (item.room_id !== roomId || seen.has(item.id)) throw new Error('CHAT_HISTORY_MISMATCH')
    if (previous) {
      const newer = timeKey(item.created_at) - timeKey(previous.created_at)
      if (previous.room_id !== roomId || newer > 0n || (newer === 0n && item.id >= previous.id))
        throw new Error('CHAT_CURSOR_INVALID')
    }
    if (item.deleted_at) {
      item.body = ''
      item.reply = null
      item.document_id = null
      item.reactions = []
    }
    seen.add(item.id)
    previous = item
  }
  return page
}

const stamp = new Intl.DateTimeFormat('de-DE', { dateStyle: 'short', timeStyle: 'short' })
export function chatTime(at: string) {
  return stamp.format(new Date(at))
}
