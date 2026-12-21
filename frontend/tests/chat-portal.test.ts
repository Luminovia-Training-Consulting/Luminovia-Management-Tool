import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import {
  chatContacts,
  startConversation,
  chatDirectory,
  executeChat,
  readConversation,
} from '../app/lib/chat-portal'
import { chatError } from '../app/lib/chat-history'
import { messageReceipt, preferenceRequest, readRequest, textRequest } from '../app/lib/chat-actions'

const room = '8e3e2681-95a8-459b-8173-3ad83903e868'
const anchor = 'ad38f68b-1598-43b6-9e31-42b988086cf6'
const actor = 'ddfe2f45-f939-4da5-8e37-63d5460c059f'
const message = {
  id: anchor,
  room_id: room,
  sender_id: actor,
  sender_name: 'Person',
  body: 'Termin',
  created_at: '2026-03-04T10:00:00.123456+00:00',
  deleted_at: null,
  edited_at: null,
  document_id: null,
  reactions: [],
}
const conversation = {
  id: room,
  kind: 'dm',
  title: 'Termin',
  unread_count: 0,
  manual_unread: true,
  personal_deleted: false,
  last_message_at: null,
  last_message_preview: null,
  muted: false,
}

function portal(data: Record<string, unknown>, failure?: string) {
  const session = { user: { id: actor }, access_token: 'test' } as Session
  const getSession = vi.fn(async () => ({ data: { session } }))
  const controller = new AbortController()
  const rpc = vi.fn((...[name]: [string, unknown]) => ({
    setHeader(key: string, value: string) {
      expect([key, value]).toEqual(['Authorization', 'Bearer test'])
      return {
        async abortSignal(signal: AbortSignal) {
          expect(signal).toBe(controller.signal)
          return name === failure
            ? { error: { code: 'PT503' }, status: 503 }
            : { data: data[name], status: 200 }
        },
      }
    },
  }))
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  return { ctx: { session, client, signal: controller.signal }, getSession, rpc, controller }
}

describe('Chat-Integration', () => {
  it('creates direct conversations only for contacts selected from the current projection', async () => {
    const peer = { id: anchor, display_name: 'Person' }
    const { ctx, rpc } = portal({ chat_contacts: [peer, { id: actor, display_name: 'Me' }], create_dm: room })
    const list = await chatContacts(ctx)
    expect(list).toEqual([peer])
    await expect(startConversation(ctx, list, actor)).rejects.toThrow('CHAT_INVALID_CONTACT')
    await expect(startConversation(ctx, list, room)).rejects.toThrow('CHAT_INVALID_CONTACT')
    expect(rpc).toHaveBeenCalledTimes(1)
    await expect(startConversation(ctx, list, anchor)).resolves.toBe(room)
    expect(rpc).toHaveBeenLastCalledWith('create_dm', { p_user_id: anchor })
  })
  const listing = {
    chat_rooms_with_manual_unread: [conversation, { ...conversation, id: actor }],
    chat_personal_archives: [actor],
    chat_pinned_rooms: [actor],
  }
  it('keeps archive and manual unread flags separate from pin ordering', async () => {
    const { ctx } = portal(listing)
    const { rooms, pinsAvailable } = await chatDirectory(ctx)
    expect(pinsAvailable).toBe(true)
    expect(rooms[0]).toMatchObject({ id: actor, archived: true, pinned: true, unread: true })
    expect(rooms[1]).toMatchObject({ id: room, archived: false, pinned: false, unread: true })
  })

  it('degrades optional pins but never mixes archives into active conversations on failure', async () => {
    expect((await chatDirectory(portal(listing, 'chat_pinned_rooms').ctx)).pinsAvailable).toBe(false)
    await expect(chatDirectory(portal(listing, 'chat_personal_archives').ctx)).rejects.toMatchObject({
      status: 503,
    })
  })

  it('uses the exact cursor for history and a distinct request for linked messages', async () => {
    const { ctx, rpc } = portal({ chat_history_page: [], chat_history_context: [message] })
    await readConversation(ctx, room, message)
    expect(rpc).toHaveBeenLastCalledWith('chat_history_page', {
      p_room_id: room,
      p_before_id: anchor,
      p_before_at: message.created_at,
      p_search: '',
    })
    expect(await readConversation(ctx, room, undefined, anchor)).toEqual([message])
    expect(rpc).toHaveBeenLastCalledWith('chat_history_context', { p_room_id: room, p_message_id: anchor })
  })

  it('does not silently substitute recent messages for missing or malformed links', async () => {
    const { ctx, rpc } = portal({ chat_history_context: null })
    expect(await readConversation(ctx, room, undefined, 'bad')).toEqual([])
    expect(rpc).not.toHaveBeenCalled()
    expect(await readConversation(ctx, room, undefined, anchor)).toEqual([])
    expect(rpc).toHaveBeenCalledTimes(1)
  })

  it('rejects mismatched, deleted and oversized context responses', async () => {
    const oversize = Array.from({ length: 9 }, (_, index) => ({
      ...message,
      id: index ? crypto.randomUUID() : anchor,
      created_at: new Date(Date.parse(message.created_at) - index * 1000).toISOString(),
    }))
    for (const data of [
      [{ ...message, room_id: actor }],
      [{ ...message, id: actor }],
      [{ ...message, deleted_at: message.created_at }],
      oversize,
    ]) {
      await expect(
        readConversation(portal({ chat_history_context: data }).ctx, room, undefined, anchor),
      ).rejects.toThrow()
    }
  })

  it('distinguishes muting from read position and toggles only the selected pin', async () => {
    const { ctx, rpc } = portal(listing)
    const selected = (await chatDirectory(ctx)).rooms[1]!
    await executeChat(ctx, preferenceRequest('mute', selected))
    expect(rpc).toHaveBeenLastCalledWith('mark_chat_read', {
      p_room_id: room,
      p_message_id: null,
      p_muted: true,
    })
    await executeChat(ctx, readRequest(selected, message))
    expect(rpc).toHaveBeenLastCalledWith('mark_chat_read', {
      p_room_id: room,
      p_message_id: anchor,
      p_muted: null,
    })
    await executeChat(ctx, preferenceRequest('pin', selected))
    expect(rpc).toHaveBeenLastCalledWith('set_chat_pin', { p_room_id: room, p_pinned: true })
  })

  it('only submits an explicit send once and leaves retries to the caller', async () => {
    const { ctx, rpc } = portal({ send_chat_reply: anchor })
    const command = textRequest(room, 'Ja', message)
    expect(messageReceipt(await executeChat(ctx, command))).toBe(anchor)
    expect(rpc).toHaveBeenCalledExactlyOnceWith('send_chat_reply', command.args)
    const failed = portal({}, 'send_chat_reply')
    await expect(executeChat(failed.ctx, command)).rejects.toMatchObject({ status: 503 })
    expect(failed.rpc).toHaveBeenCalledTimes(1)
  })

  it('rejects cancelled requests, stale sends and responses after session changes', async () => {
    const { ctx, controller, rpc, getSession } = portal({ chat_history_page: [message] })
    const changed = { data: { session: { ...ctx.session, access_token: 'changed' } } }
    getSession.mockResolvedValueOnce(changed)
    await expect(executeChat(ctx, textRequest(room, 'Hallo'))).rejects.toThrow('session_changed')
    expect(rpc).not.toHaveBeenCalled()
    getSession.mockResolvedValueOnce({ data: { session: ctx.session } }).mockResolvedValueOnce(changed)
    await expect(readConversation(ctx, room)).rejects.toThrow('session_changed')
    controller.abort()
    await expect(readConversation(ctx, room)).rejects.toThrow()
    expect(rpc).toHaveBeenCalledTimes(1)
    expect(chatError({ status: 403 })).toBe('denied')
    expect(chatError(new Error('session_changed'))).toBe('denied')
  })
})
