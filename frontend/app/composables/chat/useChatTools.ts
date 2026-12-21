import { computed, ref, shallowRef, watch, type ComputedRef } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { chatError, type ChatMention, type ChatMessage, type ChatRoom } from '~/lib/chat-history'
import {
  canEdit,
  candidates,
  changeGroup,
  chatCourses,
  chatGroups,
  checkedMentions,
  messageCommand,
  roomCommand,
  roomDetails,
  topicPins,
  type ChatGroups,
  type ChatRpc,
  type ChatTool,
  type GroupChange,
  type MessageChange,
  type RoomChange,
  type RoomDetails,
  type TopicPins,
} from '~/lib/chat-management'
import { sessionRequest } from '~/lib/order-request'
import { requestKey, type Attempt } from '~/lib/request-key'

export interface ChatToolsOptions {
  mode: ComputedRef<ChatTool>
  actor: ComputedRef<string>
  room: ComputedRef<ChatRoom | undefined>
  order: ComputedRef<string[]>
  message: ComputedRef<ChatMessage | undefined>
  mentions: ComputedRef<ChatMention[]>
  connected: ComputedRef<boolean>
  onDone: (room?: string, leave?: boolean) => void
}

/** Manages loading and mutations for chat room settings, group directory, mentions, and message moderation. */
export function useChatTools(opts: ChatToolsOptions) {
  const client = usePortal()
  const { session, authenticated, permissions } = usePortalAuth()
  const details = shallowRef<RoomDetails>()
  const groups = shallowRef<ChatGroups>()
  const courses = shallowRef<Awaited<ReturnType<typeof chatCourses>>>()
  const pins = shallowRef<TopicPins>()
  const people = shallowRef<ChatMention[]>([])
  const chosen = shallowRef<ChatMention[]>([])
  const editMode = ref<'edit' | 'hide' | 'remove'>()
  const body = ref('')
  const busy = ref(false)
  const error = ref('')
  const retry = ref(0)
  const state = ref<'loading' | 'unavailable' | 'denied'>()
  let rpc: ChatRpc | undefined
  let attempt: Attempt | undefined

  function searchCourses(search: string, more = false) {
    void operate(async (run) => {
      if (!groups.value?.coursePeople) return
      const previous = more ? courses.value : undefined
      if (!more) courses.value = undefined
      const result = await chatCourses(run, search, previous)
      if (run === rpc) courses.value = result
    })
  }

  watch(
    [
      () => session.value?.access_token,
      authenticated,
      () => JSON.stringify(permissions.value),
      () => opts.room.value?.owner_id,
      () => opts.message.value?.content_version,
      () => opts.message.value?.id,
      retry,
    ],
    async (_, __, cleanup) => {
      const actor = session.value
      const room = opts.room.value
      state.value = 'loading'
      rpc = undefined
      attempt = undefined
      editMode.value = undefined
      error.value = ''
      busy.value = false
      courses.value = undefined
      details.value = groups.value = pins.value = undefined
      people.value = chosen.value = []
      if (
        !client ||
        !authenticated.value ||
        !actor ||
        actor.user.id !== opts.actor.value ||
        (!room && opts.mode.value !== 'directory')
      ) {
        state.value = 'denied'
        return
      }
      const ctrl = new AbortController()
      cleanup(() => ctrl.abort())
      const run: ChatRpc = (name, args = {}) => sessionRequest(client, actor, name, args, ctrl.signal)
      rpc = run
      try {
        if (opts.mode.value === 'directory') {
          const result = await chatGroups(run, opts.actor.value, permissions.value.includes('courses.manage'))
          if (!ctrl.signal.aborted) groups.value = result
        } else if (room) {
          if (opts.mode.value === 'settings') {
            const result = await roomDetails(
              run,
              opts.actor.value,
              room,
              permissions.value,
              opts.connected.value,
            )
            if (!ctrl.signal.aborted) details.value = result
          } else if (opts.mode.value === 'mentions') {
            const result = await candidates(run, room)
            if (!ctrl.signal.aborted) {
              people.value = result
              chosen.value = result.filter((m) => opts.mentions.value.some((p) => p.user_id === m.user_id))
            }
          } else {
            const item = opts.message.value
            if (!item || item.deleted_at || item.room_id !== room.id) {
              state.value = 'denied'
              return
            }
            if (room.kind === 'topic' && opts.connected.value && item.can_moderate) {
              const result = topicPins.parse(await run('chat_topic_pinned_messages', { p_room_id: room.id }))
              if (!ctrl.signal.aborted) pins.value = result
            }
          }
        }
        if (!ctrl.signal.aborted) state.value = undefined
      } catch (reason) {
        if (!ctrl.signal.aborted) state.value = chatError(reason)
      }
    },
    { immediate: true, flush: 'sync' },
  )

  async function operate(fn: (run: ChatRpc) => Promise<void>) {
    const run = rpc
    if (!run || busy.value || state.value) return
    busy.value = true
    error.value = ''
    try {
      await fn(run)
    } catch (reason) {
      if (run === rpc) {
        if (chatError(reason) === 'denied') state.value = 'denied'
        else error.value = 'Aktion nicht bestätigt. Bitte Eingaben und aktuellen Stand prüfen.'
      }
    } finally {
      if (run === rpc) busy.value = false
    }
  }

  function startEdit() {
    const room = opts.room.value
    const item = opts.message.value
    if (!room || !item || !canEdit(item, opts.actor.value)) return
    void operate(async (run) => {
      const result = await candidates(run, room)
      if (run !== rpc) return
      people.value = result
      chosen.value = checkedMentions(item.mentions ?? [], result)
      body.value = item.body
      editMode.value = 'edit'
    })
  }

  function update(change: MessageChange) {
    void operate(async (run) => {
      if (!opts.room.value || !opts.message.value) return
      const cmd = messageCommand(
        opts.room.value,
        opts.actor.value,
        opts.message.value,
        change,
        people.value,
        opts.connected.value ? pins.value : undefined,
      )
      attempt = requestKey(cmd, attempt)
      await run(cmd.name, change.action === 'edit' ? { ...cmd.args, p_client_id: attempt.key } : cmd.args)
      if (run === rpc) opts.onDone()
    })
  }

  function manage(change: RoomChange) {
    void operate(async (run) => {
      if (!opts.room.value || !details.value) return
      const cmd = roomCommand(opts.actor.value, opts.room.value, details.value, opts.order.value, change)
      await run(cmd.name, cmd.args)
      if (run === rpc) opts.onDone(undefined, change.action === 'leave' || change.action === 'clear')
    })
  }

  function group(change: GroupChange) {
    void operate(async (run) => {
      if (!groups.value) return
      if (change.action === 'course' && !courses.value?.items.some((item) => item.id === change.job))
        throw new Error('denied')
      const target = await changeGroup(run, groups.value, change)
      if (run === rpc) opts.onDone(target)
    })
  }

  function toggle(person: ChatMention) {
    chosen.value = chosen.value.some((p) => p.user_id === person.user_id)
      ? chosen.value.filter((p) => p.user_id !== person.user_id)
      : [...chosen.value, person]
  }

  const pinned = computed(() => pins.value?.some((m) => m.id === opts.message.value?.id))

  return {
    details,
    groups,
    courses,
    pins,
    people,
    chosen,
    mode: editMode,
    body,
    busy,
    error,
    retry,
    state,
    pinned,
    searchCourses,
    startEdit,
    update,
    manage,
    group,
    toggle,
  }
}
