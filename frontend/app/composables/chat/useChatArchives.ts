import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { provide, ref, shallowRef, type ComputedRef, type InjectionKey, type Ref, type ShallowRef } from 'vue'
import { z } from 'zod'
import { chatError, type ChatError, type ChatRoom } from '../../lib/chat-history'
import { saveBlob } from '../../lib/document-download'
import { createScopedSessionRpc, sessionRequest } from '../../lib/order-request'
import type { ScopedRpc } from '../../lib/scoped-rpc'
import { safeRandomUuid } from '~/lib/random-uuid'

export const MAXIMUM_ARCHIVE_BYTES = 8 * 1024 * 1024
export const MAXIMUM_ARCHIVE_MESSAGES = 2000

const instant = z.iso.datetime({ offset: true })
const roomLabel = {
  kind: z.enum(['dm', 'general', 'topic', 'lecturer_course', 'participant_course']),
  title: z.string(),
}
const textMessage = {
  sender_name: z.string(),
  body: z.string(),
  created_at: instant,
  edited_at: instant.nullable(),
}
export const chatArchiveMessageSchema = z.strictObject({
  id: z.uuid(),
  ...textMessage,
  reply_to_id: z.uuid().nullable(),
  reactions: z.array(z.strictObject({ emoji: z.string(), count: z.number().int().positive() })),
  attachment: z
    .strictObject({
      name: z.string(),
      size_bytes: z.number().int().nonnegative(),
      mime_type: z.string(),
    })
    .nullable(),
})

export const chatArchiveExportSchema = z.strictObject({
  format: z.literal('luminovia.chat.archive'),
  version: z.literal(1),
  exported_at: instant,
  room: z.strictObject({ id: z.uuid(), ...roomLabel }),
  messages: z.array(chatArchiveMessageSchema).max(MAXIMUM_ARCHIVE_MESSAGES),
  proof: z.string().regex(/^chat-hmac-v[1-9][0-9]{0,5}:[0-9a-f]{64}$/),
})

export const chatArchiveTranscriptSchema = z.strictObject({
  format: z.literal('luminovia.chat.history'),
  version: z.literal(1),
  exported_at: instant,
  room: z.strictObject(roomLabel),
  has_older_messages: z.boolean(),
  next_before_at: instant.nullable(),
  next_before_id: z.uuid().nullable(),
  messages: z.array(z.strictObject(textMessage)).max(500),
})

export const chatArchiveImportFileSchema = z.discriminatedUnion('format', [
  chatArchiveExportSchema,
  chatArchiveTranscriptSchema,
])
export type ChatArchiveImportFile = z.infer<typeof chatArchiveImportFileSchema>

export const chatArchiveSourceSchema = z.enum(['portal', 'legacy'])
export type ChatArchiveSource = z.infer<typeof chatArchiveSourceSchema>

export const chatArchiveSummarySchema = z.strictObject({
  id: z.uuid(),
  source: chatArchiveSourceSchema,
  source_exported_at: instant,
  imported_at: instant,
  message_count: z.number().int().min(0).max(MAXIMUM_ARCHIVE_MESSAGES),
})
export type ChatArchiveSummary = z.infer<typeof chatArchiveSummarySchema>

export const chatArchiveListSchema = z.strictObject({
  items: z.array(chatArchiveSummarySchema).max(5),
})

export const chatArchiveReceiptSchema = z.strictObject({
  archive_id: z.uuid().nullable(),
  applied: z.boolean(),
  duplicate: z.boolean(),
  message_count: z.number().int().min(0).max(MAXIMUM_ARCHIVE_MESSAGES),
  source: chatArchiveSourceSchema,
  source_exported_at: instant,
})
export type ChatArchiveReceipt = z.infer<typeof chatArchiveReceiptSchema>

export const chatArchiveReaderMessageSchema = chatArchiveMessageSchema.extend({
  position: z.number().int().nonnegative(),
})
export type ChatArchiveReaderMessage = z.infer<typeof chatArchiveReaderMessageSchema>

export const chatArchivePageSchema = z.strictObject({
  archive: chatArchiveSummarySchema,
  messages: z.array(chatArchiveReaderMessageSchema).max(100),
  next_before_position: z.number().int().positive().nullable(),
})
export type ChatArchivePage = z.infer<typeof chatArchivePageSchema>

export const chatArchiveDeleteSchema = z.strictObject({ deleted: z.boolean() })
export type ChatArchiveFeedback = { tone: 'success' | 'destructive'; text: string }

export interface StagedChatArchiveImport {
  archive: ChatArchiveImportFile
  requestId: string
  receipt: ChatArchiveReceipt
  warnings: string[]
}

export class ChatArchiveClientError extends Error {
  readonly kind: 'archiveLimit' | 'archiveInvalid' | 'archiveReceipt'

  constructor(kind: 'archiveLimit' | 'archiveInvalid' | 'archiveReceipt') {
    super(kind)
    this.kind = kind
  }
}

export function archiveFilename(room: Pick<ChatRoom, 'id' | 'title'>): string {
  const safe = room.title
    .toLowerCase()
    .replace(/[^a-z0-9äöüß-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 60)
  return `chat-archiv-${safe || room.id.slice(0, 8)}-${new Date().toISOString().slice(0, 10)}.json`
}

export function chatArchiveSourceLabel(source: ChatArchiveSource | string): string {
  return source === 'portal'
    ? 'Bestätigte Portaldatei'
    : 'Ältere Verlaufsdatei · Herkunft der Datei ungeprüft'
}

export function chatArchiveErrorMessage(error: unknown): string {
  if (error instanceof ChatArchiveClientError) {
    if (error.kind === 'archiveLimit') {
      return 'Das Archiv überschreitet 2.000 Nachrichten oder 8 MiB. Lade längere Verläufe in einzelnen Seiten herunter.'
    }
    return 'Die Datei ist leer, ungültig oder stammt aus einem anderen Chat.'
  }
  const code = typeof error === 'object' && error !== null && 'code' in error ? String(error.code) : ''
  const status =
    typeof error === 'object' && error !== null && 'status' in error ? Number(error.status) : undefined
  if (chatError(error) === 'denied' || code === 'PT403' || status === 403) {
    return 'Keine Berechtigung für das Archiv dieses Gesprächs.'
  }
  if (code === '54000' || status === 413) {
    return 'Das Archiv überschreitet 2.000 Nachrichten oder 8 MiB. Lade längere Verläufe in einzelnen Seiten herunter.'
  }
  if (code === 'PT429' || status === 429) {
    return 'Dein privater Archivspeicher ist voll. Entferne eine Kopie und versuche es erneut.'
  }
  if (code === 'PT409' || status === 409) {
    return 'Die Datei konnte mit deinem aktuellen Chatverlauf nicht abgeglichen werden. Lade ein aktuelles Archiv oder eine Verlaufsseite herunter.'
  }
  if (code === '22023' || status === 400) {
    return 'Die Datei ist leer, ungültig oder stammt aus einem anderen Chat.'
  }
  return 'Archivvorgang konnte nicht abgeschlossen werden.'
}

export function buildArchiveWarnings(archive: ChatArchiveImportFile, receipt: ChatArchiveReceipt): string[] {
  const warnings: string[] = []
  if (receipt.source === 'legacy') {
    warnings.push(
      'Ältere Verlaufsdatei: Die Herkunft der Datei ist ungeprüft. Die Nachrichten werden gegen den aktuellen Verlauf abgeglichen.',
    )
  }
  if (receipt.duplicate) {
    warnings.push('Diese Datei ist bereits in deinem privaten Archiv gespeichert.')
  }
  if (archive.format === 'luminovia.chat.history' && archive.has_older_messages) {
    warnings.push('Diese Verlaufsseite enthält nicht den gesamten Verlauf des Gesprächs.')
  }
  return warnings
}

export async function parseChatArchiveFile(
  file: Pick<File, 'size' | 'text'>,
  roomId: string,
): Promise<ChatArchiveImportFile> {
  if (file.size > MAXIMUM_ARCHIVE_BYTES) throw new ChatArchiveClientError('archiveLimit')
  const rawText = await file.text()
  if (!rawText.trim()) throw new ChatArchiveClientError('archiveInvalid')
  let parsed: unknown
  try {
    parsed = JSON.parse(rawText)
  } catch {
    throw new ChatArchiveClientError('archiveInvalid')
  }
  const result = chatArchiveImportFileSchema.safeParse(parsed)
  if (!result.success) throw new ChatArchiveClientError('archiveInvalid')
  const archive = result.data
  if (archive.format === 'luminovia.chat.archive') {
    if (archive.room.id !== roomId) throw new ChatArchiveClientError('archiveInvalid')
  } else if (!archive.messages.length) {
    throw new ChatArchiveClientError('archiveInvalid')
  }
  return archive
}

function validateArchiveReceipt(archive: ChatArchiveImportFile, receipt: ChatArchiveReceipt, apply: boolean) {
  const expectedSource: ChatArchiveSource = archive.format === 'luminovia.chat.archive' ? 'portal' : 'legacy'
  if (
    receipt.applied !== apply ||
    (apply && !receipt.archive_id) ||
    receipt.source !== expectedSource ||
    (receipt.duplicate
      ? receipt.message_count > archive.messages.length
      : receipt.message_count !== archive.messages.length)
  ) {
    throw new ChatArchiveClientError('archiveReceipt')
  }
}

export async function previewChatArchiveImport(
  rpc: ScopedRpc,
  roomId: string,
  file: Pick<File, 'size' | 'text'>,
  requestId = safeRandomUuid(),
): Promise<StagedChatArchiveImport> {
  const validRoomId = z.uuid().parse(roomId)
  const validRequestId = z.uuid().parse(requestId)
  const archive = await parseChatArchiveFile(file, validRoomId)
  const raw = await rpc('import_chat_archive', {
    p_room_id: validRoomId,
    p_archive: archive,
    p_request_id: validRequestId,
    p_apply: false,
  })
  const receipt = chatArchiveReceiptSchema.parse(raw)
  validateArchiveReceipt(archive, receipt, false)
  return {
    archive,
    requestId: validRequestId,
    receipt,
    warnings: buildArchiveWarnings(archive, receipt),
  }
}

export async function confirmChatArchiveImport(
  rpc: ScopedRpc,
  roomId: string,
  staged: StagedChatArchiveImport,
): Promise<ChatArchiveReceipt> {
  const validRoomId = z.uuid().parse(roomId)
  const raw = await rpc('import_chat_archive', {
    p_room_id: validRoomId,
    p_archive: staged.archive,
    p_request_id: staged.requestId,
    p_apply: true,
  })
  const receipt = chatArchiveReceiptSchema.parse(raw)
  validateArchiveReceipt(staged.archive, receipt, true)
  return receipt
}

export async function readChatArchivePage(
  rpc: ScopedRpc,
  roomId: string,
  archiveId: string,
  beforePosition: number | null,
): Promise<ChatArchivePage> {
  const validRoomId = z.uuid().parse(roomId)
  const validArchiveId = z.uuid().parse(archiveId)
  if (
    beforePosition !== null &&
    (!Number.isInteger(beforePosition) || beforePosition < 1 || beforePosition > MAXIMUM_ARCHIVE_MESSAGES)
  ) {
    throw new ChatArchiveClientError('archiveInvalid')
  }
  const raw = await rpc('read_chat_archive', {
    p_room_id: validRoomId,
    p_archive_id: validArchiveId,
    p_before_position: beforePosition,
  })
  const page = chatArchivePageSchema.parse(raw)
  if (page.archive.id !== validArchiveId) throw new ChatArchiveClientError('archiveReceipt')
  return {
    ...page,
    messages: [...page.messages].sort((a, b) => a.position - b.position),
  }
}

export interface ChatArchivesBridge {
  stagedImport: ShallowRef<StagedChatArchiveImport | null>
  importBusy: Ref<boolean>
  importError: Ref<string>
  readerPage: ShallowRef<ChatArchivePage | null>
  readerLoading: Ref<boolean>
  readerError: Ref<string>
  lookingAtOlder: Ref<boolean>
  stageImportFile: (file: File) => Promise<void>
  confirmImport: () => Promise<void>
  clearStagedImport: () => void
  openArchive: (archiveId: string, beforePosition: number | null) => Promise<void>
  closeArchiveReader: () => void
}

export const CHAT_ARCHIVES_KEY: InjectionKey<ChatArchivesBridge> = Symbol('luminovia-chat-archives')

export function useChatArchives(options: {
  client: SupabaseClient | null | undefined
  session: Readonly<Ref<Session | null>>
  selected: ComputedRef<ChatRoom | undefined>
  actor: ComputedRef<string | undefined>
  getDeleteSignal: () => AbortSignal
}) {
  const archiveDialogOpen = ref(false)
  const archiveItems = shallowRef<ChatArchiveSummary[]>([])
  const archiveLoading = ref(false)
  const archiveError = ref<ChatError>()
  const archiveBusy = ref('')
  const archiveFeedback = ref<ChatArchiveFeedback>()
  const confirmDeleteArchiveId = ref('')

  const stagedImport = shallowRef<StagedChatArchiveImport | null>(null)
  const importBusy = ref(false)
  const importError = ref('')
  const readerPage = shallowRef<ChatArchivePage | null>(null)
  const readerLoading = ref(false)
  const readerError = ref('')
  const lookingAtOlder = ref(false)

  let listController: AbortController | undefined
  let importController: AbortController | undefined
  let readerController: AbortController | undefined

  function resetArchiveState() {
    listController?.abort()
    importController?.abort()
    readerController?.abort()
    listController = undefined
    importController = undefined
    readerController = undefined
    archiveDialogOpen.value = false
    archiveItems.value = []
    archiveLoading.value = false
    archiveError.value = undefined
    archiveBusy.value = ''
    archiveFeedback.value = undefined
    confirmDeleteArchiveId.value = ''
    stagedImport.value = null
    importBusy.value = false
    importError.value = ''
    readerPage.value = null
    readerLoading.value = false
    readerError.value = ''
    lookingAtOlder.value = false
  }

  function scopedRpc(signal: AbortSignal): ScopedRpc | undefined {
    const owner = options.session.value
    if (!options.client || !owner) return undefined
    return createScopedSessionRpc(options.client, owner, signal)
  }

  async function loadChatArchives() {
    const owner = options.session.value
    const room = options.selected.value
    if (!options.client || !owner || !room) return
    listController?.abort()
    const controller = new AbortController()
    listController = controller
    archiveLoading.value = true
    archiveError.value = undefined
    confirmDeleteArchiveId.value = ''
    try {
      const raw = await sessionRequest(
        options.client,
        owner,
        'list_chat_archives',
        { p_room_id: room.id },
        controller.signal,
      )
      if (controller.signal.aborted || options.selected.value?.id !== room.id) return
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
    if (!options.selected.value || !options.actor.value) return
    archiveFeedback.value = undefined
    importError.value = ''
    readerError.value = ''
    archiveDialogOpen.value = true
    void loadChatArchives()
  }

  function onArchiveDialogToggle(open: boolean) {
    if (!open && !archiveBusy.value && !importBusy.value) resetArchiveState()
  }

  async function exportChatArchive() {
    const owner = options.session.value
    const room = options.selected.value
    if (!options.client || !owner || !room || archiveBusy.value) return
    archiveBusy.value = 'export'
    archiveFeedback.value = undefined
    const signal = options.getDeleteSignal()
    try {
      const raw = await sessionRequest(
        options.client,
        owner,
        'export_chat_archive',
        { p_room_id: room.id },
        signal,
      )
      if (signal.aborted || options.selected.value?.id !== room.id) return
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
      if (!signal.aborted && options.selected.value?.id === room.id && archiveBusy.value === 'export') {
        archiveBusy.value = ''
      }
    }
  }

  async function deleteChatArchive(archiveId: string) {
    const owner = options.session.value
    const room = options.selected.value
    if (!options.client || !owner || !room || archiveBusy.value) return
    archiveBusy.value = archiveId
    archiveFeedback.value = undefined
    confirmDeleteArchiveId.value = ''
    const signal = options.getDeleteSignal()
    try {
      const raw = await sessionRequest(
        options.client,
        owner,
        'delete_chat_archive',
        { p_room_id: room.id, p_archive_id: archiveId },
        signal,
      )
      if (signal.aborted || options.selected.value?.id !== room.id) return
      const { deleted } = chatArchiveDeleteSchema.parse(raw)
      archiveItems.value = archiveItems.value.filter((item) => item.id !== archiveId)
      if (readerPage.value?.archive.id === archiveId) {
        readerPage.value = null
        lookingAtOlder.value = false
      }
      archiveFeedback.value = {
        tone: 'success',
        text: deleted ? 'Archiv gelöscht.' : 'Archiv war bereits entfernt.',
      }
    } catch (error) {
      if (signal.aborted || options.selected.value?.id !== room.id) return
      archiveFeedback.value = {
        tone: 'destructive',
        text:
          chatError(error) === 'denied'
            ? 'Keine Berechtigung zum Löschen dieses Archivs.'
            : 'Archiv konnte nicht gelöscht werden.',
      }
    } finally {
      if (!signal.aborted && options.selected.value?.id === room.id && archiveBusy.value === archiveId) {
        archiveBusy.value = ''
      }
    }
  }

  function clearStagedImport() {
    importController?.abort()
    stagedImport.value = null
    importError.value = ''
    importBusy.value = false
  }

  async function stageImportFile(file: File) {
    const room = options.selected.value
    if (!room || importBusy.value || archiveBusy.value) return
    importController?.abort()
    const controller = new AbortController()
    importController = controller
    const rpc = scopedRpc(controller.signal)
    if (!rpc) return
    importBusy.value = true
    importError.value = ''
    stagedImport.value = null
    archiveFeedback.value = undefined
    try {
      const staged = await previewChatArchiveImport(rpc, room.id, file)
      if (!controller.signal.aborted && options.selected.value?.id === room.id) {
        stagedImport.value = staged
      }
    } catch (error) {
      if (!controller.signal.aborted) importError.value = chatArchiveErrorMessage(error)
    } finally {
      if (!controller.signal.aborted) importBusy.value = false
    }
  }

  async function confirmImport() {
    const room = options.selected.value
    const staged = stagedImport.value
    if (!room || !staged || importBusy.value || archiveBusy.value) return
    importController?.abort()
    const controller = new AbortController()
    importController = controller
    const rpc = scopedRpc(controller.signal)
    if (!rpc) return
    importBusy.value = true
    importError.value = ''
    archiveBusy.value = 'import'
    try {
      const receipt = await confirmChatArchiveImport(rpc, room.id, staged)
      if (controller.signal.aborted || options.selected.value?.id !== room.id) return
      stagedImport.value = null
      archiveFeedback.value = {
        tone: 'success',
        text: receipt.duplicate
          ? 'Diese Datei ist bereits in deinem Archiv gespeichert.'
          : 'Privates Archiv gespeichert.',
      }
      void loadChatArchives()
    } catch (error) {
      if (!controller.signal.aborted) importError.value = chatArchiveErrorMessage(error)
    } finally {
      if (!controller.signal.aborted) {
        importBusy.value = false
        if (archiveBusy.value === 'import') archiveBusy.value = ''
      }
    }
  }

  async function openArchive(archiveId: string, beforePosition: number | null) {
    const room = options.selected.value
    if (!room || readerLoading.value) return
    readerController?.abort()
    const controller = new AbortController()
    readerController = controller
    const rpc = scopedRpc(controller.signal)
    if (!rpc) return
    readerLoading.value = true
    readerError.value = ''
    confirmDeleteArchiveId.value = ''
    try {
      const page = await readChatArchivePage(rpc, room.id, archiveId, beforePosition)
      if (!controller.signal.aborted && options.selected.value?.id === room.id) {
        lookingAtOlder.value = beforePosition !== null
        readerPage.value = page
      }
    } catch (error) {
      if (!controller.signal.aborted) readerError.value = chatArchiveErrorMessage(error)
    } finally {
      if (!controller.signal.aborted) readerLoading.value = false
    }
  }

  function closeArchiveReader() {
    readerController?.abort()
    readerPage.value = null
    readerError.value = ''
    readerLoading.value = false
    lookingAtOlder.value = false
  }

  provide(CHAT_ARCHIVES_KEY, {
    stagedImport,
    importBusy,
    importError,
    readerPage,
    readerLoading,
    readerError,
    lookingAtOlder,
    stageImportFile,
    confirmImport,
    clearStagedImport,
    openArchive,
    closeArchiveReader,
  })

  return {
    archiveDialogOpen,
    archiveItems,
    archiveLoading,
    archiveError,
    archiveBusy,
    archiveFeedback,
    confirmDeleteArchiveId,
    resetArchiveState,
    loadChatArchives,
    openArchiveDialog,
    onArchiveDialogToggle,
    exportChatArchive,
    deleteChatArchive,
  }
}
