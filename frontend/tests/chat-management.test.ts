import { describe, it, expect, vi } from 'vitest'
import { chatRooms, type ChatMessage } from '../app/lib/chat-history'
import { textRequest } from '../app/lib/chat-actions'
import {
  canEdit,
  canManage,
  changeGroup,
  chatGroups,
  clearRooms,
  loungeAccess,
  openLounge,
  messageCommand,
  roomCommand,
  roomDetails,
} from '../app/lib/chat-management'
const id = crypto.randomUUID(),
  actor = crypto.randomUUID(),
  other = crypto.randomUUID(),
  now = Date.now()
const room = chatRooms(
  [
    {
      id,
      kind: 'topic',
      owner_id: actor,
      title: 'Kurs',
      unread_count: 0,
      manual_unread: false,
      personal_deleted: false,
      last_message_at: null,
      last_message_preview: null,
      muted: false,
    },
  ],
  [],
  [id],
)[0]!
const msg: ChatMessage = {
  id: crypto.randomUUID(),
  sender_id: actor,
  room_id: id,
  sender_name: 'Mark',
  body: 'Hallo',
  created_at: new Date(now).toISOString(),
  content_version: 3,
  deleted_at: null,
  edited_at: null,
  document_id: null,
  reactions: [{ emoji: '👍', mine: true, count: 1 }],
}
const person = { user_id: other, display_name: 'Anna' }
describe('Chat controls', () => {
  it('edits only own unexpired messages at the version being displayed', () => {
    const change = { action: 'edit', body: 'Hi', version: 3, people: [person] } as const
    const edit = { ...change, people: [person] }
    expect(canEdit(msg, actor, now + 900000)).toBe(false)
    expect(() => messageCommand(room, actor, msg, { ...edit, version: 2 }, [person])).toThrow()
    expect(() => messageCommand(room, other, msg, edit, [person])).toThrow()
    expect(() => messageCommand(room, actor, msg, edit, [])).toThrow()
    expect(messageCommand(room, actor, msg, edit, [person])).toEqual({
      name: 'edit_message_with_mentions',
      args: { p_message_id: msg.id, p_mention_ids: [other], p_body: 'Hi', p_expected_version: 3 },
    })
  })
  it('includes mentions in the idempotency key and rejects duplicate recipients', () => {
    const before = textRequest(room.id, 'Hi')
    const next = textRequest(room.id, 'Hi', undefined, before.retry, undefined, [other])
    expect(next.retry.clientId).not.toBe(before.retry.clientId)
    expect(next.args.p_mention_ids).toEqual([other])
    expect(() => textRequest(room.id, 'Hi', undefined, before.retry, undefined, [other, other])).toThrow()
  })
  it('uses authoritative moderator, room and reaction fields', () => {
    expect(() => messageCommand(room, other, msg, { action: 'remove' }, [])).toThrow()
    expect(() =>
      messageCommand(room, other, { ...msg, room_id: actor, can_moderate: true }, { action: 'remove' }, []),
    ).toThrow()
    expect(messageCommand(room, other, { ...msg, can_moderate: true }, { action: 'remove' }, []).name).toBe(
      'delete_message',
    )
    expect(messageCommand(room, actor, msg, { action: 'react', emoji: '👍' }, []).args).toMatchObject({
      p_remove: true,
    })
    expect(() => messageCommand(room, actor, msg, { action: 'pin' }, [], [])).toThrow()
    expect(
      messageCommand(room, actor, { ...msg, can_moderate: true }, { action: 'pin' }, [], []).args,
    ).toMatchObject({ p_pinned: true })
  })
  it('never treats course managers as group owners or DM admins', () => {
    expect(canManage(room, other, ['courses.manage'])).toBe(false)
    expect(canManage({ ...room, kind: 'dm' }, actor, ['courses.manage'])).toBe(false)
    expect(canManage({ ...room, kind: 'participant_course' }, other, ['courses.manage'])).toBe(true)
  })
  it('preserves optimistic versions and restricts invitation-only rooms', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce({ title: 'Kurs', description: null, version: 5 })
      .mockResolvedValueOnce([{ id: other, display_name: 'Anna', roles: ['lecturer'] }])
      .mockResolvedValueOnce(true)
      .mockResolvedValueOnce([])
    const details = await roomDetails(rpc, actor, room, [], false)
    expect(
      roomCommand(actor, room, details, [], { action: 'save', title: 'Kurs 2', description: '' }).args,
    ).toMatchObject({ p_expected_version: 5 })
    expect(roomCommand(actor, room, details, [], { action: 'invite', id: other }).name).toBe(
      'invite_topic_member',
    )
    expect(() => roomCommand(actor, room, details, [], { action: 'add', id: other })).toThrow()
    expect(() => roomCommand(actor, room, details, [], { action: 'transfer', id: other })).toThrow()
    expect(
      roomCommand(actor, room, details, [other, id], { action: 'move', direction: 'up' }).args,
    ).toMatchObject({ p_expected_order: [other, id] })
  })
  it('uses a scoped inbox and never creates rooms for participants', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce(['participant'])
      .mockResolvedValueOnce([{ id: other, room_id: id, title: 'Kurs', inviter_name: 'Anna' }])
      .mockResolvedValueOnce(id)
    const data = await chatGroups(rpc, actor)
    await expect(
      changeGroup(rpc, data, { action: 'create', title: 'Gruppe', people: [], strict: true }),
    ).rejects.toThrow()
    await expect(changeGroup(rpc, data, { action: 'respond', id: other, accept: true })).resolves.toBe(id)
    expect(rpc).toHaveBeenCalledTimes(3)
  })
  it('opens the lounge from the list or creates it, and only for lecturers', async () => {
    const general = { ...room, kind: 'general' as const, id: other }
    const rpc = vi.fn().mockResolvedValue(id)
    await expect(openLounge(rpc, [room, general])).resolves.toBe(other)
    expect(rpc).not.toHaveBeenCalled()
    await expect(openLounge(rpc, [room])).resolves.toBe(id)
    expect(rpc).toHaveBeenCalledWith('ensure_general_chat')
    await expect(loungeAccess(vi.fn().mockResolvedValue(['lecturer']), actor)).resolves.toBe(true)
    await expect(loungeAccess(vi.fn().mockResolvedValue(['participant']), actor)).resolves.toBe(false)
  })
  it('removes chats only for me, reports failures and refuses unknown rooms', async () => {
    const rpc = vi.fn().mockResolvedValueOnce(null).mockRejectedValueOnce(new Error('x'))
    const second = { ...room, id: other }
    await expect(clearRooms(rpc, [room, second], [id, other, id])).resolves.toEqual([other])
    expect(rpc).toHaveBeenCalledWith('clear_personal_chat', { p_room_id: id })
    await expect(clearRooms(rpc, [room], [crypto.randomUUID()])).rejects.toThrow('CHAT_DENIED')
    await expect(clearRooms(rpc, [room], [])).rejects.toThrow('CHAT_DENIED')
  })
})
