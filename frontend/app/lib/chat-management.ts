import { pageSchema, type PickerPage } from '../../shared/jobs/job-picker'
import {
  retentionHoursSchema as retentionHours,
  retentionPolicySchema as roomRetention,
  uuid as id,
} from '../../shared/wire/zod-primitives'
import { z } from 'zod'
import { chatMention, type ChatMessage, type ChatMention, type ChatRoom } from './chat-history'
import { mentionIds } from './chat-actions'
export type ChatTool = 'message' | 'mentions' | 'settings' | 'directory'
export type ChatRpc = (name: string, args?: Record<string, unknown>) => Promise<unknown>
export const quickReactions = ['👍', '❤️', '🎉', '💡', '👀', '✅'] as const
const denied = (): never => {
  throw Object.assign(new Error('CHAT_DENIED'), { status: 403 })
}
const stickerBodyPattern = /^\[\[sticker:[a-z]+\]\]$/
export function canEdit(message: ChatMessage, actor: string, now = Date.now()) {
  const age = now - Date.parse(message.created_at)
  return (
    !message.deleted_at &&
    message.sender_id === actor &&
    !!message.content_version &&
    age < 900000 &&
    !stickerBodyPattern.test(message.body.trim())
  )
}
export function canManage(room: ChatRoom, actor: string, permissions: readonly string[]) {
  return (
    room.kind !== 'dm' &&
    room.kind !== 'general' &&
    (room.owner_id === actor || (room.kind !== 'topic' && permissions.includes('courses.manage')))
  )
}
export const topicPins = z.array(
  z.object({ id, sender_name: z.string(), body: z.string(), created_at: z.iso.datetime({ offset: true }) }),
)
export type TopicPins = z.infer<typeof topicPins>
export async function candidates(request: ChatRpc, room: ChatRoom) {
  return z.array(chatMention).parse(await request('chat_mention_candidates', { p_room_id: room.id }))
}
export function checkedMentions(selected: ChatMention[], available: ChatMention[]) {
  const ids = mentionIds(selected.map((person) => person.user_id))
  return ids.map((key) => available.find((m) => m.user_id === key) ?? denied())
}
export type MessageChange =
  | { action: 'hide' | 'remove' }
  | { action: 'edit'; body: string; people: ChatMention[]; version: number }
  | { action: 'react'; emoji: string }
  | { action: 'pin' }
export function messageCommand(
  room: ChatRoom,
  actor: string,
  message: ChatMessage,
  input: MessageChange,
  people: ChatMention[],
  pins?: TopicPins,
) {
  if (message.room_id !== room.id || message.deleted_at) return denied()
  const args = { p_message_id: id.parse(message.id) }
  switch (input.action) {
    case 'react': {
      const emoji = quickReactions.find((e) => e === input.emoji)
      if (!emoji) return denied()
      return {
        name: 'react_to_message',
        args: {
          ...args,
          p_emoji: emoji,
          p_remove: message.reactions.some((r) => r.emoji === emoji && r.mine),
        },
      }
    }
    case 'edit': {
      if (!canEdit(message, actor) || message.content_version !== input.version) return denied()
      const text = z.string().max(8000).parse(input.body).trim()
      if ((!text && !message.document_id) || text.includes('\0')) throw new Error('invalid_text')
      return {
        name: 'edit_message_with_mentions',
        args: {
          ...args,
          p_body: text,
          p_expected_version: input.version,
          p_mention_ids: checkedMentions(input.people, people).map((p) => p.user_id),
        },
      }
    }
    case 'pin':
      if (!pins || room.kind !== 'topic' || !message.can_moderate) return denied()
      return {
        name: 'set_chat_topic_message_pin',
        args: { ...args, p_pinned: !pins.some((m) => m.id === message.id) },
      }
    case 'remove':
      if (message.sender_id !== actor && !message.can_moderate) return denied()
      return { name: 'delete_message', args }
    case 'hide':
      return { name: 'hide_chat_message', args }
  }
}
const group = z.object({
  title: z.string().nullable(),
  description: z.string().nullable(),
  version: z.number().int().positive(),
})
const contacts = z.array(z.object({ id, display_name: z.string(), roles: z.array(z.string()) }))
const staff = ['admin', 'owner', 'management', 'lecturer', 'senior_lecturer']
const outgoing = z.array(z.object({ id, invitee_name: z.string() }))
const incoming = z.array(z.object({ id, room_id: id, title: z.string(), inviter_name: z.string() }))
export type RoomRetention = z.infer<typeof roomRetention>
export async function roomDetails(
  request: ChatRpc,
  actor: string,
  room: ChatRoom,
  permissions: readonly string[],
) {
  const args = { p_room_id: room.id }
  const manager = canManage(room, actor, permissions)
  const owned = room.kind === 'topic' && room.owner_id === actor
  const [members, settings, people, strict, invites, pins, retention] = await Promise.all([
    room.kind === 'dm'
      ? []
      : request('chat_room_members', args).then((raw) => z.array(chatMention).parse(raw)),
    room.kind === 'dm' || room.kind === 'general'
      ? undefined
      : request('chat_group_settings', args).then((raw) => group.parse(raw)),
    manager ? request('chat_contacts').then((raw) => contacts.parse(raw)) : [],
    room.kind === 'topic'
      ? request('topic_invitation_only', args).then((raw) => z.boolean().parse(raw))
      : undefined,
    owned ? request('topic_invitation_sent', args).then((raw) => outgoing.parse(raw)) : [],
    room.kind === 'topic'
      ? Promise.resolve(request('chat_topic_pinned_messages', args))
          .then((raw) => topicPins.parse(raw))
          .catch(() => [])
      : [],
    Promise.resolve(request('chat_retention_policy', args))
      .then((raw) => roomRetention.parse(raw))
      .catch(() => undefined),
  ])
  const available = people.filter(
    (p) =>
      p.id !== actor &&
      !members.some((m) => m.user_id === p.id) &&
      (room.kind === 'participant_course' || p.roles.some((role) => staff.includes(role))),
  )
  return { room: room.id, members, settings, available, strict, invites, pins, retention, manager, owned }
}
export type RoomDetails = Awaited<ReturnType<typeof roomDetails>>
export type RoomChange =
  | { action: 'clear' | 'leave' | 'strict' }
  | { action: 'save'; title: string; description: string }
  | { action: 'retention'; hours: number | null }
  | { action: 'move'; direction: 'up' | 'down' }
  | { action: 'transfer' | 'invite' | 'revoke' | 'add' | 'remove'; id: string }
  | { action: 'origin'; id: string; independent: boolean }
export function roomCommand(
  actor: string,
  room: ChatRoom,
  details: RoomDetails,
  order: string[],
  change: RoomChange,
) {
  if (details.room !== room.id) return denied()
  const base = { p_room_id: room.id }
  const topic = room.kind === 'topic'
  const owner = topic && room.owner_id === actor
  const member = 'id' in change && details.members.some((m) => m.user_id === change.id)
  const available = 'id' in change && details.available.some((m) => m.id === change.id)
  switch (change.action) {
    case 'clear':
      return { name: 'clear_personal_chat', args: base }
    case 'leave':
      if (!topic || owner || !details.members.some((m) => m.user_id === actor)) return denied()
      return { name: 'leave_topic_group', args: base }
    case 'retention':
      if (!details.retention?.can_edit) return denied()
      return {
        name: 'set_chat_retention_policy',
        args: {
          ...base,
          p_hours: change.hours === null ? null : retentionHours.parse(change.hours),
          p_expected_version: details.retention.version,
        },
      }
    case 'move': {
      const index = order.indexOf(room.id)
      if (!room.pinned || index < 0 || !order[index + (change.direction === 'up' ? -1 : 1)]) return denied()
      return {
        name: 'move_chat_pin',
        args: { ...base, p_direction: change.direction, p_expected_order: order },
      }
    }
  }
  if (!details.manager) return denied()
  switch (change.action) {
    case 'save':
      if (!details.settings) return denied()
      return {
        name: 'update_chat_group_settings',
        args: {
          ...base,
          p_title: z.string().trim().min(1).max(120).parse(change.title),
          p_description: z.string().max(2000).parse(change.description),
          p_expected_version: details.settings.version,
        },
      }
    case 'transfer':
      if (!owner || !member || change.id === actor) return denied()
      return { name: 'transfer_topic_group_owner', args: { ...base, p_new_owner_id: change.id } }
    case 'strict':
      if (!owner || details.strict === undefined) return denied()
      return {
        name: 'set_topic_invitation_only',
        args: { ...base, p_expected: details.strict, p_enabled: !details.strict },
      }
    case 'invite':
      if (!owner || !available) return denied()
      return { name: 'invite_topic_member', args: { ...base, p_invitee_id: change.id } }
    case 'revoke':
      if (!owner || !details.invites.some((m) => m.id === change.id)) return denied()
      return { name: 'revoke_topic_invitation', args: { p_id: change.id } }
    case 'origin':
      if (room.kind !== 'participant_course' || !member || change.id === room.owner_id) return denied()
      return {
        name: 'resolve_participant_chat_origin',
        args: { p_room: room.id, p_user: change.id, p_independent: change.independent },
      }
    case 'add':
    case 'remove': {
      if (
        change.action === 'add'
          ? !available || (topic && details.strict !== false)
          : !member ||
            change.id === room.owner_id ||
            (change.id === actor && room.kind !== 'participant_course')
      )
        return denied()
      return {
        name: 'manage_chat_member',
        args: { ...base, p_user_id: change.id, p_remove: change.action === 'remove' },
      }
    }
  }
}
export async function chatCourses(rpc: ChatRpc, search: string, previous?: PickerPage, selected?: string) {
  const page = pageSchema.parse(
    await rpc('job_picker', {
      p_purpose: 'participant_course',
      p_search: z.string().trim().max(120).parse(search),
      p_limit: 40,
      p_selected_id: selected ? id.parse(selected) : null,
      p_cursor: previous?.next_cursor ?? null,
    }),
  )
  if (
    page.selected?.id !== selected ||
    page.items.some((item) => !item.course_run_id) ||
    (page.selected && !page.selected.course_run_id) ||
    (page.next_cursor && page.next_cursor.id === previous?.next_cursor?.id)
  )
    return denied()
  const items = previous ? [...previous.items, ...page.items] : page.items
  if (new Set(items.map((item) => item.id)).size !== items.length) return denied()
  return { ...page, items }
}
export async function chatGroups(request: ChatRpc, actor: string, courseAccess = false) {
  const [roles, inbox] = await Promise.all([
    request('session_directory', { p_lookup: 'roles', user: actor }).then((raw) =>
      z.array(z.string()).parse(raw),
    ),
    request('topic_invitation_inbox').then((raw) => incoming.parse(raw)),
  ])
  const canCreate = roles.some((role) => staff.includes(role))
  const directory = canCreate
    ? contacts.parse(await request('chat_contacts')).filter((m) => m.id !== actor)
    : []
  const people = directory.filter((m) => m.roles.some((role) => staff.includes(role)))
  return {
    inbox,
    people,
    coursePeople: courseAccess && canCreate ? directory : undefined,
    canCreate,
    lounge: roles.some((role) => ['admin', 'owner', 'lecturer', 'senior_lecturer'].includes(role)),
  }
}
export type ChatGroups = Awaited<ReturnType<typeof chatGroups>>
export type GroupChange =
  | { action: 'lounge' }
  | { action: 'create'; title: string; people: string[]; strict: boolean }
  | { action: 'course'; job: string; title: string; people: string[] }
  | { action: 'respond'; id: string; accept: boolean }
export async function changeGroup(request: ChatRpc, groups: ChatGroups, change: GroupChange) {
  if (change.action === 'lounge') {
    if (!groups.lounge) return denied()
    return id.parse(await request('ensure_general_chat'))
  }
  if (change.action === 'respond') {
    const invite = groups.inbox.find((row) => row.id === change.id)
    if (!invite) return denied()
    const target = id.parse(
      await request('respond_topic_invitation', { p_id: invite.id, p_accept: change.accept }),
    )
    if (target !== invite.room_id) return denied()
    return change.accept ? target : undefined
  }
  const directory = change.action === 'course' ? groups.coursePeople : groups.people
  if (!groups.canCreate || !directory || change.people.some((key) => !directory.some((m) => m.id === key)))
    return denied()
  const title = z.string().trim().min(1).max(120).parse(change.title)
  const ids = z.array(id).max(60).parse(change.people)
  if (new Set(ids).size !== ids.length) return denied()
  if (change.action === 'course') {
    const result = await chatCourses(request, '', undefined, change.job)
    if (!result.selected) return denied()
    return id.parse(
      await request('create_chat_group', {
        p_kind: 'participant_course',
        p_title: title,
        p_member_ids: ids,
        p_job_id: result.selected.id,
      }),
    )
  }
  return id.parse(
    await (change.strict
      ? request('create_invitation_only_topic', { p_title: title, p_invitee_ids: ids })
      : request('create_chat_group', { p_kind: 'topic', p_title: title, p_member_ids: ids, p_job_id: null })),
  )
}
export async function loungeAccess(request: ChatRpc, actor: string) {
  const roles = z
    .array(z.string())
    .parse(await request('session_directory', { p_lookup: 'roles', user: actor }))
  return roles.some((role) => ['admin', 'owner', 'lecturer', 'senior_lecturer'].includes(role))
}
export async function openLounge(request: ChatRpc, rooms: readonly ChatRoom[]) {
  const existing = rooms.find((item) => item.kind === 'general')
  return existing ? existing.id : id.parse(await request('ensure_general_chat'))
}
/** Remove conversations only for the current user; every id must be a listed room. Returns the failed ids. */
export async function clearRooms(request: ChatRpc, rooms: readonly ChatRoom[], ids: readonly string[]) {
  const unique = [...new Set(ids)]
  if (!unique.length || unique.length > 100 || unique.some((key) => !rooms.some((item) => item.id === key)))
    return denied()
  const results = await Promise.allSettled(
    unique.map((key) => request('clear_personal_chat', { p_room_id: key })),
  )
  return unique.filter((_, index) => results[index]?.status === 'rejected')
}
