import { useRoute, useRouter } from '#app'
import { computed, onMounted, onScopeDispose, provide, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { formatChatBodyPreview } from '~/components/molecules/ChatMessageRow.vue'
import { useChatFilters } from '~/composables/chat/useChatFilters'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import {
  chatError,
  chatPage,
  historySize,
  type ChatError,
  type ChatMessage,
  type ChatRoom,
} from '~/lib/chat-history'
import { clearRooms, openLounge, type ChatRpc } from '~/lib/chat-management'
import { chatDirectory, executeChat } from '~/lib/chat-portal'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { formatDateTimeDe } from '~/lib/format-cache'
import { sessionRequest } from '~/lib/order-request'
import {
  invalidatePortalQueriesForUser,
  peekPortalQuery,
  portalDomainKey,
  swrPortalQuery,
} from '~/lib/query-client'

const CHAT_DIRECTORY_CACHE_PREFIX = 'chat:directory'
const CHAT_DIRECTORY_TTL_MS = 30_000
type CachedChatDirectory = { rooms: ChatRoom[]; pinsAvailable: boolean }

const chatArchiveSummarySchema = z.object({
  id: z.uuid(),
  source: z.string(),
  source_exported_at: z.iso.datetime({ offset: true }),
  imported_at: z.iso.datetime({ offset: true }),
  message_count: z.number().int().nonnegative(),
})
export type ChatArchiveSummary = z.infer<typeof chatArchiveSummarySchema>
export type ChatArchiveFeedback = { tone: 'success' | 'destructive'; text: string }

const chatArchiveListSchema = z.object({ items: z.array(chatArchiveSummarySchema) })
const chatArchiveExportSchema = z.object({
  format: z.literal('luminovia.chat.archive'),
  version: z.literal(1),
  exported_at: z.string(),
  room: z.object({ id: z.uuid(), kind: z.string(), title: z.string() }),
  messages: z.array(z.unknown()),
  proof: z.string().min(1),
})
const chatArchiveDeleteSchema = z.object({ deleted: z.boolean() })

/** Manages chat directory, room actions, in-thread search, archives, and room deletion. */
export function useChatWorkspace() {
  const client = usePortal()
  const { authenticated, session, permissions } = usePortalAuth()
  const { roles: sessionRoles } = useSessionRoles(
    () => authenticated.value && Boolean(session.value?.user.id),
  )
  const route = useRoute()
  const router = useRouter()
  const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
  const scope = computed(() => JSON.stringify([actor.value, permissions.value]))
  const selectedId = computed(() =>
    typeof route.query.room === 'string' ? route.query.room.toLowerCase() : '',
  )
  const anchor = computed(() => {
    const target = route.query.message
    return target === undefined ? undefined : typeof target === 'string' ? target.toLowerCase() : ''
  })
  const rooms = shallowRef<ChatRoom[]>([])
  const selected = computed(() => rooms.value.find((room) => room.id === selectedId.value))
  const pinnedOrder = computed(() => rooms.value.filter((room) => room.pinned).map((room) => room.id))
  const {
    search,
    archive,
    unread,
    roomKind,
    limit,
    showFilters,
    category,
    filterKey,
    facets,
    facetStatus,
    retryFilters,
    categories,
    choices,
    filtered,
    visible,
    hasActiveFilters,
    toggleFilters,
    resetFilters,
  } = useChatFilters(rooms, scope)
  const facetsLoaded = computed(() => !!facets.value)
  const directoryLoading = ref(false)
  const directoryError = ref<ChatError>()
  const pinsAvailable = ref(false)
  const refreshVersion = ref(0)
  const threadBusy = ref(false)
  const threadSearchOpen = ref(false)
  const lounge = computed(
    () =>
      rooms.value.some((item) => item.kind === 'general') ||
      sessionRoles.value.some((role) => ['admin', 'owner', 'lecturer', 'senior_lecturer'].includes(role)),
  )
  const removing = ref(false)
  const notice = ref('')
  const directoryToolOpen = ref(false)
  const contactsOpen = ref(false)
  const archiveDialogOpen = ref(false)
  const archiveItems = shallowRef<ChatArchiveSummary[]>([])
  const archiveLoading = ref(false)
  const archiveError = ref<ChatError>()
  const archiveBusy = ref('')
  const archiveFeedback = ref<ChatArchiveFeedback>()
  const confirmDeleteArchiveId = ref('')
  const canDeleteRooms = ref(false)
  const deleteRoomTarget = shallowRef<ChatRoom>()
  let deleteAccessCheckedFor = ''
  let deleteAbort = new AbortController()
  const deleteCtx = computed<DeletionContext | undefined>(() =>
    client && session.value ? { client, session: session.value, signal: deleteAbort.signal } : undefined,
  )

  function invalidateChatDirectoryCache() {
    if (actor.value) invalidatePortalQueriesForUser(actor.value, CHAT_DIRECTORY_CACHE_PREFIX)
  }

  provide('luminovia-chat-room-delete', {
    canDelete: canDeleteRooms,
    requestAccess(room: ChatRoom) {
      if (room.kind === 'dm' || room.kind === 'general') return
      const owner = session.value
      if (!client || !owner || deleteAccessCheckedFor === owner.user.id) return
      deleteAccessCheckedFor = owner.user.id
      const signal = deleteAbort.signal
      void deletionAccess({ client, session: owner, signal })
        .then((access) => {
          if (!signal.aborted && session.value?.user.id === owner.user.id)
            canDeleteRooms.value = access.can_admin && access.kinds.includes('chat_room')
        })
        .catch(() => {})
    },
    openDelete(room: ChatRoom) {
      if (!canDeleteRooms.value || room.kind === 'dm' || room.kind === 'general') return
      deleteRoomTarget.value = room
    },
  })

  const contactTarget = computed(() =>
    route.query.contact === undefined
      ? undefined
      : typeof route.query.contact === 'string'
        ? route.query.contact.toLowerCase()
        : '',
  )
  const threadSearch = ref('')
  const searchResults = shallowRef<ChatMessage[]>([])
  const searchCursor = shallowRef<ChatMessage>()
  const searchHasMore = ref(false)
  const searchLoadingMore = ref(false)
  const searchLoading = ref(false)
  const searchError = ref<ChatError>()
  const searchedTerm = ref('')
  const searchRetry = ref(0)
  let directory: AbortController | undefined
  let searchController: AbortController | undefined
  let autoReadController: AbortController | undefined
  let archiveController: AbortController | undefined
  let lastAutoRead = ''
  let checkedAt = 0

  function archiveFilename(room: ChatRoom): string {
    const safe = room.title
      .toLowerCase()
      .replace(/[^a-z0-9äöüß-]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 60)
    return `chat-archiv-${safe || room.id.slice(0, 8)}-${new Date().toISOString().slice(0, 10)}.json`
  }

  function resetArchiveState() {
    archiveController?.abort()
    archiveController = undefined
    archiveDialogOpen.value = false
    archiveItems.value = []
    archiveLoading.value = false
    archiveError.value = undefined
    archiveBusy.value = ''
    archiveFeedback.value = undefined
    confirmDeleteArchiveId.value = ''
  }

  async function loadChatArchives() {
    const owner = session.value
    const room = selected.value
    if (!client || !owner || !room) return
    archiveController?.abort()
    const controller = new AbortController()
    archiveController = controller
    archiveLoading.value = true
    archiveError.value = undefined
    confirmDeleteArchiveId.value = ''
    try {
      const raw = await sessionRequest(
        client,
        owner,
        'list_chat_archives',
        { p_room_id: room.id },
        controller.signal,
      )
      if (controller.signal.aborted || selected.value?.id !== room.id) return
      archiveItems.value = chatArchiveListSchema.parse(raw).items
    } catch (error) {
      if (!controller.signal.aborted) {
        archiveItems.value = []
        archiveError.value = chatError(error)
      }
    } finally {
      if (!controller.signal.aborted) archiveLoading.value = false
    }
  }

  function openArchiveDialog() {
    if (!selected.value || !actor.value) return
    archiveFeedback.value = undefined
    archiveDialogOpen.value = true
    void loadChatArchives()
  }

  function onArchiveDialogToggle(open: boolean) {
    if (!open && !archiveBusy.value) resetArchiveState()
  }

  async function exportChatArchive() {
    const owner = session.value
    const room = selected.value
    if (!client || !owner || !room || archiveBusy.value) return
    archiveBusy.value = 'export'
    archiveFeedback.value = undefined
    const signal = deleteAbort.signal
    try {
      const raw = await sessionRequest(client, owner, 'export_chat_archive', { p_room_id: room.id }, signal)
      if (signal.aborted || selected.value?.id !== room.id) return
      chatArchiveExportSchema.parse(raw)
      saveBlob(new Blob([JSON.stringify(raw, null, 2)], { type: 'application/json' }), archiveFilename(room))
      archiveFeedback.value = {
        tone: 'success',
        text: 'Signiertes Chat-Archiv wurde als JSON heruntergeladen.',
      }
    } catch (error) {
      if (signal.aborted) return
      const status =
        typeof error === 'object' && error !== null && 'status' in error ? Number(error.status) : undefined
      archiveFeedback.value = {
        tone: 'destructive',
        text:
          chatError(error) === 'denied'
            ? 'Keine Berechtigung für das Archiv dieses Gesprächs.'
            : status === 413
              ? 'Das Archiv ist zu groß (max. 2.000 Nachrichten / 8 MiB).'
              : 'Chat-Archiv konnte nicht erstellt werden.',
      }
    } finally {
      if (!signal.aborted && selected.value?.id === room.id && archiveBusy.value === 'export')
        archiveBusy.value = ''
    }
  }

  async function deleteChatArchive(archiveId: string) {
    const owner = session.value
    const room = selected.value
    if (!client || !owner || !room || archiveBusy.value) return
    archiveBusy.value = archiveId
    archiveFeedback.value = undefined
    confirmDeleteArchiveId.value = ''
    const signal = deleteAbort.signal
    try {
      const raw = await sessionRequest(
        client,
        owner,
        'delete_chat_archive',
        { p_room_id: room.id, p_archive_id: archiveId },
        signal,
      )
      if (signal.aborted || selected.value?.id !== room.id) return
      const { deleted } = chatArchiveDeleteSchema.parse(raw)
      archiveItems.value = archiveItems.value.filter((item) => item.id !== archiveId)
      archiveFeedback.value = {
        tone: 'success',
        text: deleted ? 'Archiv gelöscht.' : 'Archiv war bereits entfernt.',
      }
    } catch (error) {
      if (signal.aborted || selected.value?.id !== room.id) return
      archiveFeedback.value = {
        tone: 'destructive',
        text:
          chatError(error) === 'denied'
            ? 'Keine Berechtigung zum Löschen dieses Archivs.'
            : 'Archiv konnte nicht gelöscht werden.',
      }
    } finally {
      if (!signal.aborted && selected.value?.id === room.id && archiveBusy.value === archiveId)
        archiveBusy.value = ''
    }
  }

  function onRoomDeleted() {
    const deletedId = deleteRoomTarget.value?.id
    deleteRoomTarget.value = undefined
    if (!deletedId) return
    invalidateChatDirectoryCache()
    removeRoom(deletedId)
    if (selectedId.value === deletedId) select()
    notice.value = 'Chatraum endgültig gelöscht.'
    void refresh()
  }

  async function changed(room?: string, leave = false) {
    directoryToolOpen.value = false
    const origin = selectedId.value
    if (leave && origin) {
      rooms.value = rooms.value.map((item) =>
        item.id === origin ? { ...item, personal_deleted: true } : item,
      )
      select()
    } else if (leave) {
      select()
    }
    invalidateChatDirectoryCache()
    await refresh()
    if (room && origin === selectedId.value && rooms.value.some((item) => item.id === room)) select(room)
  }

  function select(room?: string, message?: string) {
    contactsOpen.value = false
    const query = { ...route.query }
    delete query.contact
    if (room && message) query.message = message
    else delete query.message
    if (room) query.room = room
    else delete query.room
    void router.replace({ query })
  }

  function closeThreadSearch() {
    threadSearch.value = ''
    threadSearchOpen.value = false
  }

  function selectSearchHit(messageId: string) {
    if (!selected.value) return
    select(selected.value.id, messageId)
    closeThreadSearch()
  }

  function contactStarted(room: string) {
    invalidateChatDirectoryCache()
    select(room)
    void refresh()
  }

  function removeRoom(roomId: string) {
    rooms.value = rooms.value.filter((item) => item.id !== roomId)
  }

  function revokeRoom(roomId: string) {
    directory?.abort()
    invalidateChatDirectoryCache()
    removeRoom(roomId)
    void refresh()
  }

  function rpcFor(signal: AbortSignal): ChatRpc | undefined {
    const owner = session.value
    if (!client || !owner) return undefined
    return (name, args = {}) => sessionRequest(client, owner, name, args, signal)
  }

  async function enterLounge() {
    const run = rpcFor(deleteAbort.signal)
    if (!run || removing.value) return
    removing.value = true
    notice.value = ''
    try {
      const target = await openLounge(run, rooms.value)
      if (!rooms.value.some((item) => item.id === target)) await refresh()
      select(target)
    } catch {
      notice.value = 'Die Dozierenden-Lounge konnte nicht geöffnet werden.'
    } finally {
      removing.value = false
    }
  }

  async function removeMany(ids: string[]) {
    const run = rpcFor(deleteAbort.signal)
    if (!run || removing.value) return
    removing.value = true
    notice.value = ''
    try {
      const failed = await clearRooms(run, rooms.value, ids)
      if (ids.includes(selectedId.value) && !failed.includes(selectedId.value)) select()
      rooms.value = rooms.value.map((item) =>
        ids.includes(item.id) && !failed.includes(item.id) ? { ...item, personal_deleted: true } : item,
      )
      if (failed.length) notice.value = failed.length + ' Chat(s) konnten nicht entfernt werden.'
      invalidateChatDirectoryCache()
      void refresh()
    } catch {
      notice.value = 'Chats konnten nicht entfernt werden.'
    } finally {
      removing.value = false
    }
  }

  async function archiveMany(ids: string[], targetArchived: boolean) {
    const owner = session.value
    if (!client || !owner || removing.value) return
    const targets = rooms.value.filter(
      (item) =>
        ids.includes(item.id) &&
        (item.kind === 'dm' || item.kind === 'topic') &&
        item.archived !== targetArchived,
    )
    if (!targets.length) return
    removing.value = true
    notice.value = ''
    const signal = deleteAbort.signal
    try {
      const results = await Promise.allSettled(
        targets.map((room) =>
          executeChat(
            { client, session: owner, signal },
            { name: 'set_chat_personal_archive', args: { p_room_id: room.id, p_archived: targetArchived } },
          ),
        ),
      )
      if (signal.aborted) return
      const updated = new Set<string>()
      let failed = 0
      results.forEach((result, index) => {
        const target = targets[index]
        if (!target) return
        if (result.status === 'fulfilled') updated.add(target.id)
        else failed++
      })
      if (updated.size) {
        rooms.value = rooms.value.map((item) =>
          updated.has(item.id) ? { ...item, archived: targetArchived } : item,
        )
      }
      if (failed) {
        notice.value = targetArchived
          ? failed + ' Chat(s) konnten nicht archiviert werden.'
          : failed + ' Chat(s) konnten nicht aus dem Archiv geholt werden.'
      }
      invalidateChatDirectoryCache()
      void refresh()
    } finally {
      if (!signal.aborted) removing.value = false
    }
  }

  async function markReadMany(ids: string[]) {
    const owner = session.value
    if (!client || !owner || removing.value) return
    const targets = rooms.value.filter((item) => ids.includes(item.id) && item.unread)
    if (!targets.length) return
    removing.value = true
    notice.value = ''
    const signal = deleteAbort.signal
    try {
      const results = await Promise.allSettled(
        targets.map((room) =>
          room.unread_count > 0
            ? sessionRequest(
                client,
                owner,
                'mark_chat_read',
                { p_room_id: room.id, p_message_id: null, p_muted: null },
                signal,
              )
            : sessionRequest(client, owner, 'clear_chat_manual_unread', { p_room_id: room.id }, signal),
        ),
      )
      if (signal.aborted) return
      const updated = new Set<string>()
      let failed = 0
      results.forEach((result, index) => {
        const target = targets[index]
        if (!target) return
        if (result.status === 'fulfilled') updated.add(target.id)
        else failed++
      })
      if (updated.size) {
        rooms.value = rooms.value.map((item) =>
          updated.has(item.id) ? { ...item, unread_count: 0, manual_unread: false, unread: false } : item,
        )
      }
      if (failed) notice.value = failed + ' Chat(s) konnten nicht als gelesen markiert werden.'
      invalidateChatDirectoryCache()
      void refresh()
    } finally {
      if (!signal.aborted) removing.value = false
    }
  }

  async function markUnreadMany(ids: string[]) {
    const owner = session.value
    if (!client || !owner || removing.value) return
    const targets = rooms.value.filter((item) => ids.includes(item.id) && !item.unread)
    if (!targets.length) return
    removing.value = true
    notice.value = ''
    const signal = deleteAbort.signal
    try {
      const results = await Promise.allSettled(
        targets.map((room) =>
          sessionRequest(client, owner, 'mark_chat_unread', { p_room_id: room.id }, signal),
        ),
      )
      if (signal.aborted) return
      const updated = new Set<string>()
      let failed = 0
      results.forEach((result, index) => {
        const target = targets[index]
        if (!target) return
        if (result.status === 'fulfilled') updated.add(target.id)
        else failed++
      })
      if (updated.size) {
        rooms.value = rooms.value.map((item) =>
          updated.has(item.id) ? { ...item, manual_unread: true, unread: true } : item,
        )
      }
      if (failed) notice.value = failed + ' Chat(s) konnten nicht als ungelesen markiert werden.'
      invalidateChatDirectoryCache()
      void refresh()
    } finally {
      if (!signal.aborted) removing.value = false
    }
  }

  async function pinMany(ids: string[], targetPinned: boolean) {
    const owner = session.value
    if (!client || !owner || removing.value) return
    const targets = rooms.value.filter((item) => ids.includes(item.id) && item.pinned !== targetPinned)
    if (!targets.length) return
    removing.value = true
    notice.value = ''
    const signal = deleteAbort.signal
    try {
      const results = await Promise.allSettled(
        targets.map((room) =>
          sessionRequest(
            client,
            owner,
            'set_chat_pin',
            { p_room_id: room.id, p_pinned: targetPinned },
            signal,
          ),
        ),
      )
      if (signal.aborted) return
      const updated = new Set<string>()
      let failed = 0
      results.forEach((result, index) => {
        const target = targets[index]
        if (!target) return
        if (result.status === 'fulfilled') updated.add(target.id)
        else failed++
      })
      if (updated.size) {
        rooms.value = rooms.value.map((item) =>
          updated.has(item.id) ? { ...item, pinned: targetPinned } : item,
        )
      }
      if (failed) {
        notice.value = targetPinned
          ? failed + ' Chat(s) konnten nicht angepinnt werden.'
          : failed + ' Chat(s) konnten nicht gelöst werden.'
      }
      invalidateChatDirectoryCache()
      void refresh()
    } finally {
      if (!signal.aborted) removing.value = false
    }
  }

  async function muteMany(ids: string[], targetMuted: boolean) {
    const owner = session.value
    if (!client || !owner || removing.value) return
    const targets = rooms.value.filter((item) => ids.includes(item.id) && item.muted !== targetMuted)
    if (!targets.length) return
    removing.value = true
    notice.value = ''
    const signal = deleteAbort.signal
    try {
      const results = await Promise.allSettled(
        targets.map((room) =>
          sessionRequest(
            client,
            owner,
            'mark_chat_read',
            { p_room_id: room.id, p_message_id: null, p_muted: targetMuted },
            signal,
          ),
        ),
      )
      if (signal.aborted) return
      const updated = new Set<string>()
      let failed = 0
      results.forEach((result, index) => {
        const target = targets[index]
        if (!target) return
        if (result.status === 'fulfilled') updated.add(target.id)
        else failed++
      })
      if (updated.size) {
        rooms.value = rooms.value.map((item) =>
          updated.has(item.id) ? { ...item, muted: targetMuted } : item,
        )
      }
      if (failed) {
        notice.value = targetMuted
          ? failed + ' Chat(s) konnten nicht stummgeschaltet werden.'
          : failed + ' Stummschaltung für ' + failed + ' Chat(s) konnte nicht aufgehoben werden.'
      }
      invalidateChatDirectoryCache()
      void refresh()
    } finally {
      if (!signal.aborted) removing.value = false
    }
  }

  async function refresh() {
    directory?.abort()
    directory = new AbortController()
    const { signal } = directory
    directoryLoading.value = true
    directoryError.value = undefined
    checkedAt = Date.now()
    try {
      const owner = session.value
      if (!client || !owner || !actor.value) throw new Error('CHAT_UNAVAILABLE')
      const userId = actor.value
      const cacheKey = portalDomainKey(userId, CHAT_DIRECTORY_CACHE_PREFIX)
      const applyDirectory = (result: CachedChatDirectory) => {
        pinsAvailable.value = result.pinsAvailable
        const previous = selected.value
        if (facets.value) retryFilters.value++
        rooms.value = result.rooms
        if (previous && previous.id === selected.value?.id) {
          if (previous.archived !== selected.value.archived) archive.value = selected.value.archived
          refreshVersion.value++
        }
      }
      const cached = peekPortalQuery<CachedChatDirectory>(cacheKey)
      if (cached) {
        applyDirectory(cached)
        directoryLoading.value = false
      }
      const result = await swrPortalQuery(
        cacheKey,
        CHAT_DIRECTORY_TTL_MS,
        (bgSignal) => chatDirectory({ client, session: owner, signal: bgSignal }),
        (fresh) => {
          if (!signal.aborted && actor.value === userId) applyDirectory(fresh)
        },
        signal,
      )
      if (signal.aborted) return
      if (!cached || result !== cached) applyDirectory(result)
    } catch (error) {
      if (signal.aborted) return
      if (!rooms.value.length) directoryError.value = chatError(error)
    } finally {
      if (!signal.aborted) directoryLoading.value = false
    }
  }

  watch(
    [scope, contactTarget, selectedId],
    () => {
      contactsOpen.value = contactTarget.value !== undefined && !!actor.value
    },
    { immediate: true, flush: 'sync' },
  )
  watch(
    scope,
    () => {
      deleteAbort.abort()
      deleteAbort = new AbortController()
      canDeleteRooms.value = false
      deleteAccessCheckedFor = ''
      deleteRoomTarget.value = undefined
      resetArchiveState()
      rooms.value = []
      directoryToolOpen.value = false
      pinsAvailable.value = false
      resetFilters()
      if (actor.value) void refresh()
      else directory?.abort()
    },
    { immediate: true, flush: 'sync' },
  )
  watch(
    () => selected.value?.id,
    (room) => {
      threadSearch.value = ''
      searchResults.value = []
      searchCursor.value = undefined
      searchHasMore.value = false
      searchLoadingMore.value = false
      searchError.value = undefined
      searchedTerm.value = ''
      resetArchiveState()
      if (room) archive.value = selected.value?.archived ?? false
    },
    { flush: 'sync' },
  )
  watch(
    [() => selected.value?.id, () => selected.value?.unread_count, anchor, actor],
    ([roomId, unreadCount, messageAnchor, userId]) => {
      autoReadController?.abort()
      const room = selected.value
      if (
        !roomId ||
        !room ||
        !userId ||
        !client ||
        !session.value ||
        messageAnchor !== undefined ||
        room.personal_deleted ||
        !unreadCount ||
        unreadCount <= 0
      )
        return
      const signature = `${room.id}:${unreadCount}:${room.last_message_at ?? ''}`
      if (signature === lastAutoRead) return
      lastAutoRead = signature
      const controller = new AbortController()
      autoReadController = controller
      const owner = session.value
      void (async () => {
        try {
          await sessionRequest(
            client,
            owner,
            'mark_chat_read',
            { p_room_id: room.id, p_message_id: null, p_muted: null },
            controller.signal,
          )
          if (controller.signal.aborted) return
          rooms.value = rooms.value.map((item) =>
            item.id === room.id ? { ...item, unread_count: 0, manual_unread: false, unread: false } : item,
          )
        } catch {
          // Best-effort UX; manual read/unread controls remain available.
        }
      })()
    },
    { immediate: true },
  )
  watch(
    [() => selected.value?.id, threadSearch, actor, searchRetry],
    ([roomId, rawTerm, userId], _, onCleanup) => {
      searchController?.abort()
      searchError.value = undefined
      searchLoadingMore.value = false
      const term = rawTerm.trim()
      if (!roomId || !userId || !client || !session.value || !term) {
        searchLoading.value = false
        searchResults.value = []
        searchCursor.value = undefined
        searchHasMore.value = false
        searchedTerm.value = ''
        return
      }
      searchLoading.value = true
      const owner = session.value
      const timer = setTimeout(() => {
        const controller = new AbortController()
        searchController = controller
        void (async () => {
          try {
            const data = await sessionRequest(
              client,
              owner,
              'chat_history_page',
              { p_room_id: roomId, p_before_at: null, p_before_id: null, p_search: term },
              controller.signal,
            )
            if (controller.signal.aborted) return
            const rawPage = chatPage(data, roomId)
            searchResults.value = rawPage.filter((item) => !item.deleted_at)
            searchCursor.value = rawPage.at(-1)
            searchHasMore.value = rawPage.length === historySize
            searchedTerm.value = term
          } catch (error) {
            if (!controller.signal.aborted) {
              searchResults.value = []
              searchCursor.value = undefined
              searchHasMore.value = false
              searchedTerm.value = term
              searchError.value = chatError(error)
            }
          } finally {
            if (!controller.signal.aborted) searchLoading.value = false
          }
        })()
      }, 300)
      onCleanup(() => {
        clearTimeout(timer)
        searchController?.abort()
      })
    },
  )

  async function loadOlderSearchHits() {
    const room = selected.value
    const owner = session.value
    const cursor = searchCursor.value
    const term = searchedTerm.value.trim()
    if (!room || !owner || !client || !cursor || !term || !searchHasMore.value || searchLoadingMore.value)
      return
    searchController?.abort()
    const controller = new AbortController()
    searchController = controller
    searchLoadingMore.value = true
    searchError.value = undefined
    try {
      const data = await sessionRequest(
        client,
        owner,
        'chat_history_page',
        { p_room_id: room.id, p_before_at: cursor.created_at, p_before_id: cursor.id, p_search: term },
        controller.signal,
      )
      if (controller.signal.aborted || selected.value?.id !== room.id || searchedTerm.value.trim() !== term)
        return
      const rawPage = chatPage(data, room.id, cursor)
      const existingIds = new Set(searchResults.value.map((item) => item.id))
      searchResults.value = [
        ...searchResults.value,
        ...rawPage.filter((item) => !item.deleted_at && !existingIds.has(item.id)),
      ]
      searchCursor.value = rawPage.at(-1) ?? cursor
      searchHasMore.value = rawPage.length === historySize
    } catch (error) {
      if (!controller.signal.aborted) searchError.value = chatError(error)
    } finally {
      if (!controller.signal.aborted) searchLoadingMore.value = false
    }
  }

  function safeRoomSlug(room: ChatRoom): string {
    return (
      room.title
        .toLowerCase()
        .replace(/[^a-z0-9äöüß-]+/g, '-')
        .replace(/^-+|-+$/g, '')
        .slice(0, 40) || room.id.slice(0, 8)
    )
  }

  function exportSearchCsv() {
    const room = selected.value
    if (!room || !searchResults.value.length) return
    downloadCsv(
      `chat-suche-${safeRoomSlug(room)}.csv`,
      ['Datum', 'Absender', 'Nachricht', 'Nachrichten-ID'],
      searchResults.value.map((hit) => [
        hit.created_at,
        hit.sender_name,
        formatChatBodyPreview(hit.body),
        hit.id,
      ]),
    )
  }

  function exportSearchJson() {
    const room = selected.value
    if (!room || !searchResults.value.length) return
    saveBlob(
      new Blob([JSON.stringify(searchResults.value, null, 2)], { type: 'application/json;charset=utf-8' }),
      `chat-suche-${safeRoomSlug(room)}.json`,
    )
  }

  async function exportTranscript(format: 'md' | 'csv') {
    const owner = session.value
    const room = selected.value
    if (!client || !owner || !room || archiveBusy.value) return
    archiveBusy.value = `transcript-${format}`
    archiveFeedback.value = undefined
    const signal = deleteAbort.signal
    try {
      const messages: ChatMessage[] = []
      let cursor: ChatMessage | undefined
      for (let page = 0; page < 10; page++) {
        const raw = await sessionRequest(
          client,
          owner,
          'chat_history_page',
          {
            p_room_id: room.id,
            p_before_at: cursor?.created_at ?? null,
            p_before_id: cursor?.id ?? null,
            p_search: '',
          },
          signal,
        )
        if (signal.aborted || selected.value?.id !== room.id) return
        const chunk = chatPage(raw, room.id, cursor)
        messages.push(...chunk.filter((item) => !item.deleted_at))
        if (chunk.length < historySize) break
        cursor = chunk.at(-1)
        if (!cursor) break
      }
      const ordered = messages.reverse()
      if (format === 'csv') {
        downloadCsv(
          `chat-transkript-${safeRoomSlug(room)}.csv`,
          ['Datum', 'Absender', 'Nachricht', 'Nachrichten-ID'],
          ordered.map((item) => [
            item.created_at,
            item.sender_name,
            formatChatBodyPreview(item.body),
            item.id,
          ]),
        )
      } else {
        const lines = [
          `# ${room.title}`,
          '',
          ...ordered.map(
            (item) =>
              `### ${item.sender_name} (${formatDateTimeDe(item.created_at)})\n\n${formatChatBodyPreview(item.body)}\n`,
          ),
        ]
        saveBlob(
          new Blob([lines.join('\n')], { type: 'text/markdown;charset=utf-8' }),
          `chat-transkript-${safeRoomSlug(room)}.md`,
        )
      }
      archiveFeedback.value = {
        tone: 'success',
        text: `Transkript (${ordered.length} Nachrichten) als ${format === 'csv' ? 'CSV' : 'Markdown'} heruntergeladen.`,
      }
    } catch (error) {
      if (!signal.aborted) {
        archiveFeedback.value = {
          tone: 'destructive',
          text:
            chatError(error) === 'denied'
              ? 'Keine Berechtigung für den Verlauf dieses Gesprächs.'
              : 'Transkript konnte nicht erstellt werden.',
        }
      }
    } finally {
      if (!signal.aborted && selected.value?.id === room.id && archiveBusy.value === `transcript-${format}`) {
        archiveBusy.value = ''
      }
    }
  }

  watch([anchor], () => (directoryToolOpen.value = false))

  function focus() {
    if (!threadBusy.value && actor.value && Date.now() - checkedAt > 30_000 && !directoryLoading.value)
      void refresh()
  }

  onMounted(() => window.addEventListener('focus', focus))
  onScopeDispose(() => {
    window.removeEventListener('focus', focus)
    directory?.abort()
    searchController?.abort()
    autoReadController?.abort()
    deleteAbort.abort()
  })

  return {
    actor,
    scope,
    selectedId,
    anchor,
    rooms,
    selected,
    pinnedOrder,
    search,
    archive,
    unread,
    roomKind,
    limit,
    showFilters,
    category,
    filterKey,
    facetsLoaded,
    facetStatus,
    retryFilters,
    categories,
    choices,
    filtered,
    visible,
    hasActiveFilters,
    toggleFilters,
    resetFilters,
    directoryLoading,
    directoryError,
    pinsAvailable,
    refreshVersion,
    threadBusy,
    threadSearchOpen,
    lounge,
    removing,
    notice,
    directoryToolOpen,
    contactsOpen,
    archiveDialogOpen,
    archiveItems,
    archiveLoading,
    archiveError,
    archiveBusy,
    archiveFeedback,
    confirmDeleteArchiveId,
    canDeleteRooms,
    deleteRoomTarget,
    deleteCtx,
    contactTarget,
    threadSearch,
    searchResults,
    searchHasMore,
    searchLoadingMore,
    searchLoading,
    searchError,
    searchedTerm,
    searchRetry,
    loadChatArchives,
    openArchiveDialog,
    onArchiveDialogToggle,
    exportChatArchive,
    deleteChatArchive,
    onRoomDeleted,
    changed,
    select,
    closeThreadSearch,
    selectSearchHit,
    contactStarted,
    removeRoom,
    revokeRoom,
    enterLounge,
    removeMany,
    archiveMany,
    markReadMany,
    markUnreadMany,
    pinMany,
    muteMany,
    refresh,
    loadOlderSearchHits,
    exportSearchCsv,
    exportSearchJson,
    exportTranscript,
  }
}
