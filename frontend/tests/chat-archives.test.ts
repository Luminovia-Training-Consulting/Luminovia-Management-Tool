import { describe, expect, it, vi } from 'vitest'
import {
  MAXIMUM_ARCHIVE_BYTES,
  chatArchiveErrorMessage,
  confirmChatArchiveImport,
  parseChatArchiveFile,
  previewChatArchiveImport,
  readChatArchivePage,
} from '../app/composables/chat/useChatArchives'

const roomId = '90990f89-1b9a-4410-9822-3071f801e396'
const otherRoomId = '1dfa270d-07b9-4bdb-92d8-68d940d7272b'
const archiveId = '86027c97-4536-4518-878d-37aaf37a3c30'
const msgA = '11111111-1111-4111-8111-111111111111'
const msgB = '22222222-2222-4222-8222-222222222222'
const requestId = '33333333-3333-4333-8333-333333333333'
const proof = `chat-hmac-v1:${'a'.repeat(64)}`

function portalArchive(targetRoomId = roomId) {
  return {
    format: 'luminovia.chat.archive',
    version: 1,
    exported_at: '2026-12-20T10:00:00Z',
    room: { id: targetRoomId, kind: 'topic', title: 'Projekt' },
    messages: [
      {
        id: msgA,
        sender_name: 'Anna',
        body: 'Hallo',
        created_at: '2026-12-20T09:00:00Z',
        edited_at: null,
        reply_to_id: null,
        reactions: [],
        attachment: null,
      },
    ],
    proof,
  }
}

function fakeFile(contents: string, size = contents.length) {
  return { size, text: async () => contents }
}

describe('chat archive helpers', () => {
  it('enforces the 8 MiB file limit and rejects invalid or mismatched room files', async () => {
    await expect(parseChatArchiveFile(fakeFile('{}', MAXIMUM_ARCHIVE_BYTES + 1), roomId)).rejects.toThrow(
      'archiveLimit',
    )
    await expect(parseChatArchiveFile(fakeFile(''), roomId)).rejects.toThrow('archiveInvalid')
    await expect(parseChatArchiveFile(fakeFile('not-json'), roomId)).rejects.toThrow('archiveInvalid')
    await expect(
      parseChatArchiveFile(fakeFile(JSON.stringify(portalArchive(otherRoomId))), roomId),
    ).rejects.toThrow('archiveInvalid')

    const parsed = await parseChatArchiveFile(fakeFile(JSON.stringify(portalArchive())), roomId)
    expect(parsed.format).toBe('luminovia.chat.archive')
  })

  it('previews with p_apply: false and confirms with p_apply: true using the exact same request id', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce({
        archive_id: null,
        applied: false,
        duplicate: false,
        message_count: 1,
        source: 'portal',
        source_exported_at: '2026-12-20T10:00:00Z',
      })
      .mockResolvedValueOnce({
        archive_id: archiveId,
        applied: true,
        duplicate: false,
        message_count: 1,
        source: 'portal',
        source_exported_at: '2026-12-20T10:00:00Z',
      })

    const staged = await previewChatArchiveImport(
      rpc,
      roomId,
      fakeFile(JSON.stringify(portalArchive())),
      requestId,
    )
    expect(staged.requestId).toBe(requestId)
    expect(staged.warnings).toEqual([])
    expect(rpc).toHaveBeenNthCalledWith(1, 'import_chat_archive', {
      p_room_id: roomId,
      p_archive: staged.archive,
      p_request_id: requestId,
      p_apply: false,
    })

    const saved = await confirmChatArchiveImport(rpc, roomId, staged)
    expect(saved.archive_id).toBe(archiveId)
    expect(rpc).toHaveBeenNthCalledWith(2, 'import_chat_archive', {
      p_room_id: roomId,
      p_archive: staged.archive,
      p_request_id: requestId,
      p_apply: true,
    })
  })

  it('warns on legacy unverified history pages and duplicate previews', async () => {
    const legacy = {
      format: 'luminovia.chat.history',
      version: 1,
      exported_at: '2026-12-20T10:00:00Z',
      room: { kind: 'topic', title: 'Projekt' },
      has_older_messages: true,
      next_before_at: '2026-12-19T10:00:00Z',
      next_before_id: msgA,
      messages: [
        {
          sender_name: 'Anna',
          body: 'Alt',
          created_at: '2026-12-19T10:00:00Z',
          edited_at: null,
        },
      ],
    }
    const rpc = vi.fn().mockResolvedValueOnce({
      archive_id: archiveId,
      applied: false,
      duplicate: true,
      message_count: 1,
      source: 'legacy',
      source_exported_at: '2026-12-20T10:00:00Z',
    })
    const staged = await previewChatArchiveImport(rpc, roomId, fakeFile(JSON.stringify(legacy)), requestId)
    expect(staged.warnings).toHaveLength(3)
  })

  it('validates pagination cursor bounds and sorts read_chat_archive messages by position', async () => {
    const rpc = vi.fn().mockResolvedValueOnce({
      archive: {
        id: archiveId,
        source: 'portal',
        source_exported_at: '2026-12-20T10:00:00Z',
        imported_at: '2026-12-20T11:00:00Z',
        message_count: 2,
      },
      messages: [
        { ...portalArchive().messages[0], id: msgB, body: 'Zweite', position: 2 },
        { ...portalArchive().messages[0], id: msgA, body: 'Erste', position: 1 },
      ],
      next_before_position: 1,
    })

    await expect(readChatArchivePage(rpc, roomId, archiveId, 0)).rejects.toThrow('archiveInvalid')
    await expect(readChatArchivePage(rpc, roomId, archiveId, 2001)).rejects.toThrow('archiveInvalid')

    const page = await readChatArchivePage(rpc, roomId, archiveId, 50)
    expect(rpc).toHaveBeenCalledWith('read_chat_archive', {
      p_room_id: roomId,
      p_archive_id: archiveId,
      p_before_position: 50,
    })
    expect(page.messages.map((m) => m.position)).toEqual([1, 2])
    expect(page.next_before_position).toBe(1)
  })

  it('maps backend error codes to German user messages', () => {
    expect(chatArchiveErrorMessage({ code: '54000' })).toMatch(/8 MiB/)
    expect(chatArchiveErrorMessage({ code: 'PT429' })).toMatch(/Archivspeicher ist voll/)
    expect(chatArchiveErrorMessage({ code: 'PT409' })).toMatch(/nicht abgeglichen/)
    expect(chatArchiveErrorMessage({ status: 403 })).toMatch(/Keine Berechtigung/)
  })
})
