import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { chatContext, chatPage, chatRequest, chatRooms, type ChatMessage } from './chat-history'
import type { archiveRequest, preferenceRequest, readRequest, textRequest } from './chat-actions'
import { withReadRetry } from './read-retry'
import type { ScopedRpcArgTuple } from './scoped-rpc'

type Context = { client: SupabaseClient; session: Session; signal: AbortSignal }
type ChatCommand = ReturnType<
  typeof textRequest | typeof readRequest | typeof archiveRequest | typeof preferenceRequest
>

async function current({ client, session, signal }: Context) {
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
}

function request<R extends string>(ctx: Context, name: R, ...rest: ScopedRpcArgTuple<R>): Promise<unknown>
async function request(
  { client, session, signal }: Context,
  name: string,
  args: Record<string, unknown> = {},
): Promise<unknown> {
  const { data, error, status } = await client
    .rpc(name, args)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw Object.assign(new Error('CHAT_REQUEST_FAILED'), { code: error.code, status })
  return data
}

function readChat<R extends string>(ctx: Context, name: R, ...rest: ScopedRpcArgTuple<R>): Promise<unknown>
function readChat(ctx: Context, name: string, args: Record<string, unknown> = {}): Promise<unknown> {
  return withReadRetry(() => request(ctx, name, args), { signal: ctx.signal })
}

export async function chatDirectory(ctx: Context) {
  await current(ctx)
  // Never label archived conversations as active when the archive projection fails.
  const [rooms, archives, pins] = await Promise.all([
    readChat(ctx, 'chat_rooms_with_manual_unread'),
    readChat(ctx, 'chat_personal_archives'),
    readChat(ctx, 'chat_pinned_rooms').catch(() => undefined),
  ])
  await current(ctx)
  return { rooms: chatRooms(rooms, archives, pins), pinsAvailable: pins !== undefined }
}

export async function readConversation(ctx: Context, room: string, before?: ChatMessage, anchor?: string) {
  const args = chatRequest(room, before)
  if (anchor !== undefined && before) throw new Error('CHAT_INVALID_CONTEXT')
  if (anchor !== undefined && !z.uuid().safeParse(anchor).success) return []
  await current(ctx)
  const data =
    anchor === undefined
      ? await readChat(ctx, 'chat_history_page', args)
      : await readChat(ctx, 'chat_history_context', { p_room_id: room, p_message_id: anchor })
  await current(ctx)
  return anchor === undefined ? chatPage(data, room, before) : chatContext(data, room, anchor)
}

// Run a user-initiated operation once. A send retry must reuse its original client ID.
export async function executeChat(ctx: Context, command: ChatCommand) {
  await current(ctx)
  const data = await request(ctx, command.name, command.args)
  await current(ctx)
  return data
}

const chatContact = z.object({
  id: z.uuid(),
  display_name: z.string(),
  roles: z.array(z.string()).optional(),
})
export type ChatContact = z.infer<typeof chatContact>

export async function chatContacts(ctx: Context) {
  await current(ctx)
  const data = await readChat(ctx, 'chat_contacts')
  await current(ctx)
  return z
    .array(chatContact)
    .parse(data)
    .filter((person) => person.id !== ctx.session.user.id)
}

export async function startConversation(ctx: Context, contacts: readonly ChatContact[], id: string) {
  if (id === ctx.session.user.id || !contacts.some((person) => person.id === id))
    throw new Error('CHAT_INVALID_CONTACT')
  await current(ctx)
  const room = await request(ctx, 'create_dm', { p_user_id: z.uuid().parse(id) })
  await current(ctx)
  return z.uuid().parse(room)
}
