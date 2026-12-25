import { useRuntimeConfig } from '#app'
import {
  computed,
  getCurrentInstance,
  onBeforeUnmount,
  onScopeDispose,
  provide,
  ref,
  shallowRef,
  watch,
  type InjectionKey,
  type Ref,
} from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  archiveRequest,
  messageReceipt,
  preferenceRequest,
  readRequest,
  textRequest,
  type ChatAction,
  type ChatAttachment,
  type ChatRetry,
} from '~/lib/chat-actions'
import {
  chatError,
  historySize,
  type ChatError,
  type ChatMention,
  type ChatMessage,
  type ChatRoom,
} from '~/lib/chat-history'
import { messageCommand, topicPins, type ChatTool, type TopicPins } from '~/lib/chat-management'
import { executeChat, readConversation } from '~/lib/chat-portal'
import { watchChat } from '~/lib/chat-realtime'
import { downloadDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { sessionRequest } from '~/lib/order-request'
import {
  peekPortalQuery,
  portalQueryClient,
  portalQueryKey,
  removePortalQuery,
  setPortalQueryData,
} from '~/lib/query-client'
import { requestKey, type Attempt } from '~/lib/request-key'
import { safeRandomUuid } from '~/lib/random-uuid'

const MAX_BUFFERED_ROOMS = 20
const DISCONNECT_POLL_INTERVAL_MS = 15_000
const ROOM_BUFFER_PREFIX = 'chat:room-buffer'

interface BufferedRoomMessages {
  messages: ChatMessage[]
  more: boolean
}

function roomBufferKey(actor: string, roomId: string) {
  return portalQueryKey(actor, '', ROOM_BUFFER_PREFIX, roomId)
}

function writeRoomBuffer(actor: string, roomId: string, messages: ChatMessage[], more: boolean) {
  if (!actor || !roomId) return
  setPortalQueryData<BufferedRoomMessages>(roomBufferKey(actor, roomId), { messages, more })
  const buffered = portalQueryClient.getQueryCache().findAll({
    queryKey: portalQueryKey(actor, '', ROOM_BUFFER_PREFIX),
  })
  if (buffered.length > MAX_BUFFERED_ROOMS) {
    buffered.sort((a, b) => a.state.dataUpdatedAt - b.state.dataUpdatedAt)
    for (const entry of buffered.slice(0, buffered.length - MAX_BUFFERED_ROOMS)) {
      removePortalQuery(entry.queryKey)
    }
  }
}

export interface ChatInlineActions {
  react: (messageId: string, emoji: string) => void
  remove: (messageId: string, mode: 'remove' | 'hide') => void
  edit: (messageId: string, body: string) => Promise<boolean>
  sendSticker: (stickerId: string) => void
  pinnedMessages: Readonly<Ref<TopicPins>>
}

export const chatInlineActionsKey: InjectionKey<ChatInlineActions> = Symbol('luminovia-chat-inline-actions')

export interface ChatThreadOptions {
  actor: Readonly<Ref<string>>
  scope: Readonly<Ref<string>>
  room: Readonly<Ref<ChatRoom>>
  anchor: Readonly<Ref<string | undefined>>
  pinsAvailable: Readonly<Ref<boolean>>
  refreshVersion: Readonly<Ref<number>>
  onContext: (id?: string) => void
  onRefresh: () => void
  onBusy: (active: boolean) => void
  onDenied: (roomId: string) => void
  onRevoke: (roomId: string) => void
  onChanged: (room?: string, leave?: boolean) => void
}

/** Manages conversation history, realtime updates, message actions, and file transfers for a chat room. */
export function useChatThread(opts: ChatThreadOptions) {
  const config = useRuntimeConfig().public
  const client = usePortal()
  const { authenticated, session } = usePortalAuth()

  const messages = shallowRef<ChatMessage[]>([])
  const pinnedMessages = shallowRef<TopicPins>([])
  const loading = ref(false)
  const failure = ref<ChatError>()
  const more = ref(false)
  const connected = ref(false)
  const tool = ref<Exclude<ChatTool, 'directory'>>()
  const opened = ref<string>()
  const targetMessage = computed(() => messages.value.find((m) => m.id === opened.value && !m.deleted_at))
  const mentions = shallowRef<ChatMention[]>([])
  const draft = ref('')
  const replyId = ref<string>()
  const reply = computed(() => messages.value.find((item) => item.id === replyId.value && !item.deleted_at))
  const action = ref<ChatAction>()
  const notice = ref('')
  const attachment = shallowRef<ChatAttachment>()
  const retryFile = shallowRef<File>()
  let retry: ChatRetry | undefined
  let editAttempt: Attempt | undefined
  let uploadAttempt: { file: File; id: string } | undefined
  let pending: AbortController | undefined
  let history: AbortController | undefined
  let pinsCtrl: AbortController | undefined
  let disconnectPollTimer: ReturnType<typeof setTimeout> | undefined
  let disposed = false
  const reactionCtrls = new Set<AbortController>()

  function clearDisconnectPoll() {
    if (disconnectPollTimer !== undefined) {
      clearTimeout(disconnectPollTimer)
      disconnectPollTimer = undefined
    }
  }

  function abortReactions() {
    for (const ctrl of reactionCtrls) ctrl.abort()
    reactionCtrls.clear()
  }
  function options(id: string) {
    opened.value = id
    tool.value = 'message'
  }
  function applyMentions(value: ChatMention[]) {
    mentions.value = value
    tool.value = undefined
  }
  function jump(id: string) {
    tool.value = undefined
    opts.onContext(id)
  }
  function changed(room?: string, leave = false) {
    tool.value = undefined
    if (leave) {
      clearHistory()
      resetActions()
    }
    opts.onChanged(room, leave)
  }
  function clearHistory() {
    history?.abort()
    pinsCtrl?.abort()
    abortReactions()
    messages.value = []
    pinnedMessages.value = []
    more.value = false
    loading.value = false
    failure.value = undefined
  }
  function resetActions() {
    tool.value = undefined
    pending?.abort()
    abortReactions()
    attachment.value = uploadAttempt = retryFile.value = undefined
    action.value = undefined
    replyId.value = retry = editAttempt = undefined
    mentions.value = []
    notice.value = draft.value = ''
  }

  function applyReactionLocally(messageId: string, emoji: string, add: boolean) {
    messages.value = messages.value.map((item) => {
      if (item.id !== messageId) return item
      const existing = item.reactions.find((r) => r.emoji === emoji)
      if (!add) {
        return {
          ...item,
          reactions: item.reactions
            .map((r) => (r.emoji === emoji ? { ...r, count: Math.max(0, r.count - 1), mine: false } : r))
            .filter((r) => r.count > 0),
        }
      }
      if (existing) {
        return {
          ...item,
          reactions: item.reactions.map((r) =>
            r.emoji === emoji ? { ...r, count: r.count + (r.mine ? 0 : 1), mine: true } : r,
          ),
        }
      }
      return { ...item, reactions: [...item.reactions, { emoji, count: 1, mine: true }] }
    })
  }

  async function react(messageId: string, emoji: string) {
    const room = opts.room.value
    const roomId = room.id
    const owner = session.value
    if (!client || !owner || !authenticated.value || loading.value || failure.value) return
    if (opts.anchor.value !== undefined) return
    const target = messages.value.find((item) => item.id === messageId && !item.deleted_at)
    if (!target) return
    let cmd: ReturnType<typeof messageCommand>
    try {
      cmd = messageCommand(room, opts.actor.value, target, { action: 'react', emoji }, [])
    } catch {
      return
    }
    const wasMine = target.reactions.some((r) => r.emoji === emoji && r.mine)
    applyReactionLocally(messageId, emoji, !wasMine)
    const ctrl = new AbortController()
    reactionCtrls.add(ctrl)
    try {
      await sessionRequest(client, owner, cmd.name, cmd.args, ctrl.signal)
      if (!ctrl.signal.aborted && opts.room.value.id === roomId) opts.onRefresh()
    } catch (error) {
      if (!ctrl.signal.aborted && opts.room.value.id === roomId && session.value?.user.id === owner.user.id) {
        applyReactionLocally(messageId, emoji, wasMine)
        notice.value =
          chatError(error) === 'denied'
            ? 'Keine Berechtigung für diese Reaktion.'
            : 'Reaktion nicht gespeichert. Bitte erneut versuchen.'
      }
    } finally {
      reactionCtrls.delete(ctrl)
    }
  }

  async function loadPins() {
    const room = opts.room.value
    const owner = session.value
    pinsCtrl?.abort()
    if (disposed || !client || !owner || !authenticated.value || room.kind !== 'topic') {
      pinnedMessages.value = []
      return
    }
    const ctrl = new AbortController()
    pinsCtrl = ctrl
    const roomId = room.id
    try {
      const raw = await sessionRequest(
        client,
        owner,
        'chat_topic_pinned_messages',
        { p_room_id: roomId },
        ctrl.signal,
      )
      if (!ctrl.signal.aborted && opts.room.value.id === roomId) {
        pinnedMessages.value = topicPins.parse(raw)
      }
    } catch {
      if (!ctrl.signal.aborted && opts.room.value.id === roomId) {
        pinnedMessages.value = []
      }
    }
  }

  async function remove(messageId: string, mode: 'remove' | 'hide') {
    const room = opts.room.value
    const owner = session.value
    if (!client || !owner || !authenticated.value || action.value || loading.value || failure.value) return
    if (opts.anchor.value !== undefined) return
    const target = messages.value.find((item) => item.id === messageId && !item.deleted_at)
    if (!target) return
    let cmd: ReturnType<typeof messageCommand>
    try {
      cmd = messageCommand(room, opts.actor.value, target, { action: mode }, [])
    } catch {
      notice.value = 'Keine Berechtigung für diese Aktion.'
      return
    }
    pending = new AbortController()
    const { signal } = pending
    action.value = 'read'
    notice.value = ''
    try {
      await sessionRequest(client, owner, cmd.name, cmd.args, signal)
      if (signal.aborted) return
      messages.value =
        mode === 'hide'
          ? messages.value.filter((item) => item.id !== messageId)
          : messages.value.map((item) =>
              item.id === messageId
                ? {
                    ...item,
                    deleted_at: new Date().toISOString(),
                    body: '',
                    reply: null,
                    document_id: null,
                    reactions: [],
                    mentions: [],
                    can_moderate: false,
                  }
                : item,
            )
      opts.onRefresh()
    } catch (error) {
      if (!signal.aborted) {
        notice.value =
          chatError(error) === 'denied'
            ? 'Keine Berechtigung für diese Aktion.'
            : 'Nachricht konnte nicht entfernt werden.'
      }
    } finally {
      if (!signal.aborted) action.value = undefined
    }
  }

  async function sendSticker(stickerId: string) {
    const room = opts.room.value
    const owner = session.value
    if (!client || !owner || !authenticated.value || action.value || loading.value || failure.value) return
    if (opts.anchor.value !== undefined) return
    pending = new AbortController()
    const { signal } = pending
    action.value = 'send'
    notice.value = ''
    try {
      const send = textRequest(room.id, `[[sticker:${stickerId}]]`, reply.value, undefined, undefined, [])
      const data = await executeChat({ client, session: owner, signal }, send)
      if (signal.aborted) return
      messageReceipt(data)
      replyId.value = undefined
      opts.onRefresh()
    } catch (error) {
      if (!signal.aborted) {
        notice.value =
          chatError(error) === 'denied'
            ? 'Keine Berechtigung für diese Aktion.'
            : 'Sticker konnte nicht gesendet werden.'
      }
    } finally {
      if (!signal.aborted) action.value = undefined
    }
  }

  async function editMessage(messageId: string, body: string): Promise<boolean> {
    const room = opts.room.value
    const roomId = room.id
    const owner = session.value
    if (!client || !owner || !authenticated.value || action.value || loading.value || failure.value) {
      return false
    }
    if (opts.anchor.value !== undefined) return false
    const target = messages.value.find((item) => item.id === messageId && !item.deleted_at)
    if (!target || !target.content_version) return false
    let cmd: ReturnType<typeof messageCommand>
    try {
      const existingMentions = target.mentions ?? []
      cmd = messageCommand(
        room,
        opts.actor.value,
        target,
        { action: 'edit', body, people: existingMentions, version: target.content_version },
        existingMentions,
      )
    } catch {
      notice.value = 'Nachricht konnte nicht bearbeitet werden.'
      return false
    }
    pending = new AbortController()
    const { signal } = pending
    action.value = 'send'
    notice.value = ''
    try {
      editAttempt = requestKey(cmd, editAttempt)
      await sessionRequest(client, owner, cmd.name, { ...cmd.args, p_client_id: editAttempt.key }, signal)
      if (signal.aborted || opts.room.value.id !== roomId) return false
      editAttempt = undefined
      const trimmed = body.trim()
      const editedAt = new Date().toISOString()
      const updated = messages.value.map((item) =>
        item.id === messageId
          ? {
              ...item,
              body: trimmed,
              edited_at: editedAt,
              content_version: (item.content_version ?? 0) + 1,
            }
          : item,
      )
      messages.value = updated
      writeRoomBuffer(opts.actor.value, roomId, updated, more.value)
      opts.onRefresh()
      return true
    } catch (error) {
      if (!signal.aborted) {
        notice.value =
          chatError(error) === 'denied'
            ? 'Keine Berechtigung für diese Bearbeitung.'
            : 'Änderung nicht gespeichert. Bitte erneut versuchen.'
      }
      return false
    } finally {
      if (!signal.aborted) action.value = undefined
    }
  }

  provide(chatInlineActionsKey, {
    react: (messageId, emoji) => void react(messageId, emoji),
    remove: (messageId, mode) => void remove(messageId, mode),
    edit: editMessage,
    sendSticker: (stickerId) => void sendSticker(stickerId),
    pinnedMessages,
  })

  async function act(type: ChatAction, messageId?: string, file?: File) {
    const room = opts.room.value
    const owner = session.value
    if (!client || !owner || !authenticated.value || action.value || loading.value || failure.value) return
    if (opts.anchor.value !== undefined && type !== 'download') return
    if (type === 'pin' && !opts.pinsAvailable.value) return
    pending = new AbortController()
    const { signal } = pending
    action.value = type
    notice.value = ''
    try {
      if (type === 'upload') {
        if (!file || attachment.value) return
        retryFile.value = undefined
        if (uploadAttempt?.file !== file) uploadAttempt = { file, id: safeRandomUuid() }
        notice.value = 'Datei wird hochgeladen und geprüft …'
        const document = await uploadDocument(
          client,
          owner,
          config,
          { scope: 'room', kind: 'chat', roomId: room.id },
          file,
          uploadAttempt.id,
          signal,
        )
        if (!signal.aborted) {
          attachment.value = { roomId: room.id, id: document.id, name: file.name }
          uploadAttempt = undefined
          notice.value = ''
        }
        return
      }
      if (type === 'download') {
        const id = messages.value.find((item) => item.id === messageId && !item.deleted_at)?.document_id
        if (!id) throw new Error('CHAT_FILE_MISSING')
        notice.value = 'Anhang wird geladen …'
        await downloadDocument({ client, session: owner, config, documentId: id, roomId: room.id, signal })
        if (!signal.aborted) notice.value = ''
        return
      }
      if (type === 'send' && replyId.value && !reply.value) {
        notice.value =
          'Die ursprüngliche Nachricht ist nicht mehr verfügbar. Wähle eine neue Antwort oder sende erneut ohne Bezug.'
        replyId.value = undefined
        return
      }
      const send =
        type === 'send'
          ? textRequest(
              room.id,
              draft.value,
              reply.value,
              retry,
              attachment.value,
              mentions.value.map((p) => p.user_id),
            )
          : undefined
      if (send) retry = send.retry
      const request =
        send ??
        (type === 'archive'
          ? archiveRequest(room)
          : type === 'pin' || type === 'mute'
            ? preferenceRequest(type, room)
            : readRequest(room, messages.value.at(-1)))
      const data = await executeChat({ client, session: owner, signal }, request)
      if (signal.aborted) return
      if (type === 'send') {
        messageReceipt(data)
        attachment.value = uploadAttempt = retryFile.value = undefined
        mentions.value = []
        draft.value = ''
        replyId.value = retry = undefined
      }
      opts.onRefresh()
    } catch (error) {
      if (signal.aborted) return
      if (
        type === 'upload' &&
        file &&
        !(
          error instanceof Error &&
          ['file_type', 'file_size', 'HTTP 403', 'HTTP 413', 'HTTP 415', 'session_changed'].includes(
            error.message,
          )
        )
      )
        retryFile.value = file
      else if (type === 'upload') uploadAttempt = undefined
      notice.value =
        type === 'upload'
          ? uploadFailure(error)
          : chatError(error) === 'denied'
            ? 'Keine Berechtigung für diese Aktion.'
            : type === 'download'
              ? 'Der Anhang ist nicht verfügbar oder noch nicht freigegeben.'
              : type === 'send'
                ? 'Versand nicht bestätigt. Bitte erneut versuchen.'
                : 'Änderung nicht bestätigt. Aktualisiere das Gespräch.'
    } finally {
      if (!signal.aborted) action.value = undefined
    }
  }

  async function loadHistory(older = false, silent = false) {
    const room = opts.room.value
    const owner = session.value
    if (disposed || !client || !opts.actor.value || !owner) return
    failure.value = undefined
    history?.abort()
    history = new AbortController()
    const { signal } = history
    if (!silent) loading.value = true
    const before = older ? messages.value[0] : undefined
    try {
      const page = await readConversation(
        { client, session: owner, signal },
        room.id,
        before,
        opts.anchor.value,
      )
      if (signal.aborted) return
      const retained = older ? messages.value : []
      const existing = new Set(retained.map((item) => item.id))
      if (page.some((item) => existing.has(item.id))) throw new Error('CHAT_HISTORY_DUPLICATE')
      const nextMore = opts.anchor.value === undefined && page.length === historySize
      more.value = nextMore
      const next = [...page.reverse(), ...retained]
      if (older || JSON.stringify(next) !== JSON.stringify(messages.value)) messages.value = next
      if (opts.anchor.value === undefined) {
        writeRoomBuffer(opts.actor.value, room.id, messages.value, nextMore)
      }
    } catch (error) {
      if (signal.aborted) return
      const kind = chatError(error)
      if (kind === 'denied') {
        removePortalQuery(roomBufferKey(opts.actor.value, room.id))
        messages.value = []
        failure.value = kind
        opts.onDenied(room.id)
      } else if (!silent || !messages.value.length) {
        if (!messages.value.length) failure.value = kind
      }
    } finally {
      if (!signal.aborted && !silent) loading.value = false
    }
  }

  function scheduleDisconnectPoll() {
    clearDisconnectPoll()
    if (disposed || connected.value || opts.anchor.value !== undefined || failure.value) return
    disconnectPollTimer = setTimeout(() => {
      if (disposed) return
      if (
        !connected.value &&
        opts.anchor.value === undefined &&
        !failure.value &&
        !loading.value &&
        !action.value &&
        (typeof document === 'undefined' || !document.hidden) &&
        (typeof navigator === 'undefined' || navigator.onLine)
      ) {
        void loadHistory(false, true).finally(() => {
          if (!disposed) scheduleDisconnectPoll()
        })
      } else {
        scheduleDisconnectPoll()
      }
    }, DISCONNECT_POLL_INTERVAL_MS)
  }

  watch(
    () => !!action.value,
    (active) => opts.onBusy(active),
    { immediate: true },
  )
  watch([opts.anchor, failure], () => (tool.value = undefined))
  watch([opts.scope, () => opts.room.value.id], resetActions, { flush: 'sync' })
  watch(
    [() => opts.room.value.id, opts.anchor],
    ([roomId, messageAnchor]) => {
      clearDisconnectPoll()
      clearHistory()
      const cached =
        messageAnchor === undefined
          ? peekPortalQuery<BufferedRoomMessages>(roomBufferKey(opts.actor.value, roomId))
          : undefined
      if (cached) {
        messages.value = cached.messages
        more.value = cached.more
        void loadHistory(false, true)
      } else {
        void loadHistory(false, false)
      }
      void loadPins()
      scheduleDisconnectPoll()
    },
    { immediate: true, flush: 'sync' },
  )
  watch(connected, (ready) => {
    if (ready) clearDisconnectPoll()
    else scheduleDisconnectPoll()
  })
  watch(opts.refreshVersion, () => {
    void loadHistory(false, messages.value.length > 0)
    void loadPins()
  })
  watch(
    [opts.actor, () => opts.room.value.id],
    ([user, roomId], _, cleanup) => {
      connected.value = false
      if (!client || !user || !roomId) return
      cleanup(
        watchChat(client, user, roomId, {
          connected: (ready) => {
            connected.value = ready
          },
          refresh: async () => {
            await Promise.all([loadHistory(false, messages.value.length > 0), loadPins()])
          },
          revoke: () => {
            clearDisconnectPoll()
            removePortalQuery(roomBufferKey(user, roomId))
            clearHistory()
            resetActions()
            opts.onRevoke(roomId)
          },
        }),
      )
    },
    { immediate: true, flush: 'sync' },
  )
  function dispose() {
    if (disposed) return
    disposed = true
    clearDisconnectPoll()
    resetActions()
    history?.abort()
    pinsCtrl?.abort()
    opts.onBusy(false)
  }
  if (getCurrentInstance()) onBeforeUnmount(dispose)
  onScopeDispose(dispose)

  return {
    messages,
    loading,
    failure,
    more,
    connected,
    tool,
    targetMessage,
    mentions,
    draft,
    replyId,
    reply,
    action,
    notice,
    attachment,
    retryFile,
    options,
    applyMentions,
    jump,
    changed,
    act,
    react,
    remove,
    edit: editMessage,
    sendSticker,
    loadHistory,
  }
}
