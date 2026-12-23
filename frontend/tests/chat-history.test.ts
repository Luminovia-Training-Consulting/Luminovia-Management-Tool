import { describe, expect, it } from 'vitest'
import { chatError, chatKinds, chatPage, chatRequest, chatRooms, filterRooms } from '../app/lib/chat-history'

const room = '8e3e2681-95a8-459b-8173-3ad83903e868'
const other = 'ad38f68b-1598-43b6-9e31-42b988086cf6'
const hidden = 'ddfe2f45-f939-4da5-8e37-63d5460c059f'
const message = {
  id: other,
  room_id: room,
  sender_id: hidden,
  sender_name: 'Lehrkraft',
  body: 'Termin bestätigt',
  created_at: '2026-03-04T10:00:00.123456+00:00',
  deleted_at: null,
  edited_at: null,
  document_id: null,
  reactions: [],
}
const visible = {
  id: room,
  kind: 'dm',
  title: 'Rückfragen',
  unread_count: 0,
  manual_unread: true,
  personal_deleted: false,
  last_message_at: null,
  last_message_preview: null,
  muted: false,
}

describe('Persönliche Chatliste', () => {
  it('only decorates currently visible rooms and excludes cleared conversations', () => {
    const rooms = chatRooms([visible, { ...visible, id: hidden, personal_deleted: true }], [other, hidden])
    expect(rooms.map((item) => item.id)).toEqual([room, hidden])
    expect(filterRooms(rooms, '', false, false).map((item) => item.id)).toEqual([room])
    expect(rooms[0]?.archived).toBe(false)
    expect(chatKinds.general).toBe('Dozierenden-Lounge')
    expect(chatKinds.lecturer_course).toBe('Dozierenden-Kursraum')
    expect(chatKinds.participant_course).toBe('Teilnehmenden-Kursraum')
    expect(() => chatRooms([visible, visible], [])).toThrow()
  })

  it('combines archive membership, unread counters, manual markers and case-insensitive search', () => {
    const rooms = chatRooms(
      [
        visible,
        {
          ...visible,
          id: other,
          manual_unread: false,
          unread_count: 2,
          kind: 'participant_course',
          title: 'SQL',
        },
        { ...visible, id: hidden, manual_unread: false },
      ],
      [other],
    )
    expect(filterRooms(rooms, 'rückFRAGEN', false, true).map((item) => item.id)).toEqual([room])
    expect(filterRooms(rooms, '', false, false)).toHaveLength(2)
    expect(filterRooms(rooms, 'teilnehmende', true, true).map((item) => item.id)).toEqual([other])
    expect(filterRooms(rooms, 'SQL', false, false)).toEqual([])
  })
})

describe('Chatverlauf', () => {
  it('preserves the Rust cursor and refuses a cursor from another room', () => {
    expect(chatRequest(room)).toEqual({ p_room_id: room, p_before_at: null, p_before_id: null, p_search: '' })
    expect(chatRequest(room, message)).toEqual({
      p_room_id: room,
      p_before_at: message.created_at,
      p_before_id: other,
      p_search: '',
    })
    expect(() => chatRequest(other, message)).toThrow()
  })

  it('validates descending timestamp and id ordering at page boundaries', () => {
    const earlier = { ...message, id: hidden, created_at: '2026-03-04T10:00:00.123455+00:00' }
    expect(chatPage([earlier], room, message)).toHaveLength(1)
    expect(chatPage([{ ...message, id: room }], room, message)).toHaveLength(1)
    expect(() => chatPage([message], room, earlier)).toThrow()
    expect(() => chatPage([message], room, message)).toThrow()
    expect(() => chatPage([message], other)).toThrow()
    expect(() => chatPage(Array(41).fill(message), room)).toThrow()
  })

  it('discards all deleted message content including reply, document and reactions', () => {
    const deleted = {
      ...message,
      deleted_at: message.created_at,
      document_id: room,
      reply: { id: hidden, sender_name: 'Lehrkraft', body: 'Zitat' },
      reactions: [{ emoji: '👍', count: 2 }],
    }
    expect(chatPage([deleted], room)[0]).toMatchObject({
      body: '',
      document_id: null,
      reply: null,
      reactions: [],
    })
    expect(chatError({ code: '42501' })).toBe('denied')
    expect(chatError({ code: '503' })).toBe('unavailable')
  })
})
