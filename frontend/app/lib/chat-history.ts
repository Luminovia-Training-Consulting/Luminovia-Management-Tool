import { z } from 'zod'
import { getDateTimeFormatter } from './format-cache'

export type ChatError = 'denied' | 'unavailable'
export function chatError(error: unknown): ChatError {
  const code = error && typeof error === 'object' && 'code' in error ? error.code : null
  const status = error && typeof error === 'object' && 'status' in error ? error.status : null
  return (error instanceof Error && error.message === 'session_changed') ||
    status === 401 ||
    status === 403 ||
    code === '42501' ||
    code === 'PGRST301' ||
    code === 'PT403' ||
    code === 'PT401'
    ? 'denied'
    : 'unavailable'
}

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })
export const chatKinds = {
  general: 'Dozierenden-Lounge',
  dm: 'Direktnachricht',
  topic: 'Themenraum',
  lecturer_course: 'Dozierenden-Kursraum',
  participant_course: 'Teilnehmenden-Kursraum',
} as const

const room = z.object({
  id,
  owner_id: id.nullish(),
  job_id: id.nullish(),
  kind: z.enum(['general', 'dm', 'topic', 'lecturer_course', 'participant_course']),
  title: z.string(),
  unread_count: z.number().int().nonnegative(),
  manual_unread: z.boolean(),
  personal_deleted: z.boolean(),
  last_message_at: instant.nullable(),
  last_message_preview: z.string().nullable(),
  muted: z.boolean(),
})

export function chatRooms(data: unknown, archives: unknown, pins: unknown = []) {
  const ranks = new Map(
    z
      .array(id)
      .parse(pins)
      .map((key, index) => [key, index]),
  )
  const archived = new Set(z.array(id).parse(archives))
  const seen = new Set<string>()
  return z
    .array(room)
    .parse(data)
    .filter((item) => {
      if (seen.has(item.id)) throw new Error('CHAT_ROOM_DUPLICATE')
      seen.add(item.id)
      // Personally removed rooms stay addressable so they can be reopened; the list hides them.
      return true
    })
    .map((item) => {
      const title = item.kind === 'general' ? chatKinds.general : item.title.trim() || chatKinds[item.kind]
      return {
        ...item,
        title,
        pinned: ranks.has(item.id),
        archived: archived.has(item.id),
        unread: item.manual_unread || item.unread_count > 0,
        search: (title + ' ' + chatKinds[item.kind]).toLowerCase(),
      }
    })
    .sort((a, b) => (ranks.get(a.id) ?? ranks.size) - (ranks.get(b.id) ?? ranks.size))
}
export type ChatRoom = ReturnType<typeof chatRooms>[number]

export const chatFacets = z.array(
  z.object({
    room_id: id,
    category: z.enum(['company', 'staff', 'course', 'lecturer']),
    facet_key: z.string().min(1),
    label: z.string().min(1),
  }),
)
export type ChatFacet = z.infer<typeof chatFacets>[number]
export function facetIndex(rooms: ChatRoom[], rows: ChatFacet[]) {
  const known = new Set(rooms.map((row) => row.id))
  const index = new Map<string, ChatFacet[]>()
  for (const row of rows) {
    if (!known.has(row.room_id)) continue
    const list = index.get(row.room_id) ?? []
    list.push(row)
    index.set(row.room_id, list)
  }
  return index
}
export function filterRooms(
  rooms: ChatRoom[],
  term: string,
  archived: boolean,
  unread: boolean,
  facets?: Map<string, ChatFacet[]>,
  category = '',
  key = '',
) {
  const needle = term.trim().toLowerCase()
  return rooms.filter((item) => {
    if (item.personal_deleted || item.archived !== archived || (unread && !item.unread)) return false
    const fields = facets?.get(item.id)
    if (category && !fields?.some((f) => f.category === category && (!key || f.facet_key === key)))
      return false
    return item.search.includes(needle) || !!fields?.some((f) => f.label.toLowerCase().includes(needle))
  })
}

export const historySize = 40
export const chatMention = z.object({ user_id: id, display_name: z.string() })
export type ChatMention = z.infer<typeof chatMention>
const message = z.object({
  content_version: z.number().int().positive().optional(),
  mentions: z.array(chatMention).max(20).optional(),
  can_moderate: z.boolean().optional(),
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
  reactions: z.array(
    z.object({ emoji: z.string(), mine: z.boolean().optional(), count: z.number().int().positive() }),
  ),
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
      item.mentions = []
      item.can_moderate = false
    }
    seen.add(item.id)
    previous = item
  }
  return page
}

// Rust returns at most eight rows, newest first, with an inclusive visible anchor.
export function chatContext(data: unknown, roomId: string, anchor: string) {
  if (data === null) return []
  const page = chatPage(data, roomId)
  if (page.length > 8 || page[0]?.id !== anchor || page[0].deleted_at) throw new Error('CHAT_INVALID_CONTEXT')
  return page
}

export function chatTime(at: string) {
  return getDateTimeFormatter('de-DE', { dateStyle: 'short', timeStyle: 'short' }).format(new Date(at))
}
