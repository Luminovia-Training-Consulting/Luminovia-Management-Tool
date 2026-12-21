import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, it, expect, vi } from 'vitest'
import {
  discoverFiles,
  archivePage,
  restoreFile,
  linkedFile,
  fileLink,
  versions,
  pinnedVersion,
  renameFile,
  saveLabels,
  attachmentJobs,
  exactFile,
  replacement,
  type LibraryFile,
} from '../app/lib/files'
import { readDocument, downloadVersion, downloadIntakePdf } from '../app/lib/document-download'
import { uploadDocument } from '../app/lib/document-upload'
import { fileArchive } from '../app/lib/file-batch'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const version = '53536fae-7551-431c-b15e-f0e035a261f9'
const at = '2026-03-01T00:00:00.123221Z'
const row: LibraryFile = {
  id,
  owner_id: actor,
  uploaded_by: actor,
  scope: 'personal',
  room_id: null,
  job_id: null,
  kind: 'material',
  status: 'clean',
  original_name: 'Test.txt',
  mime_type: 'text/plain',
  size_bytes: 3,
  created_at: at,
  current_version_id: version,
  deleted_at: null,
  personal_tags: ['ABC'],
  personal_version: 2,
  personal_folder: 'Privat',
}
const selected = {
  id: version,
  version: 2,
  status: 'clean',
  original_name: 'Test.txt',
  created_at: at,
  sha256: 'b'.repeat(64),
}
const filters = { search: 'Kurs', tag: 'ABC', folder: 'Privat', kind: 'material', mine: true }
const config = { supabaseUrl: 'https://example.invalid/api', supabasePublishableKey: 'example' }
function fixture() {
  const session = { user: { id: actor }, access_token: 'example' } as Session
  const responses: Record<string, unknown> = {
    document_index: [row],
    document_discovery: { items: [row], next_cursor: null, has_more: false },
  }
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => ({ data: responses[key] }),
  }))
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
  } as unknown as SupabaseClient
  const ctx = { client, session, signal: new AbortController().signal, permissions: ['jobs.manage'] }
  return { ctx, responses, rpc }
}
afterEach(() => vi.unstubAllGlobals())
it('creates flat unique ZIP entries and suppresses partial or stale downloads', async () => {
  const { ctx } = fixture()
  const send = vi.fn().mockImplementation(async () => new Response('123'))
  vi.stubGlobal('fetch', send)
  const progress = vi.fn()
  const entry = { ...row, original_name: '../CON.txt' }
  const result = await fileArchive(ctx, config, [entry, entry], progress)
  const { ZipReader, BlobReader } = await import('@zip.js/zip.js')
  const reader = new ZipReader(new BlobReader(result))
  expect((await reader.getEntries()).map((item) => item.filename)).toEqual(['0001-CON.txt', '0002-CON.txt'])
  await reader.close()
  expect(progress).toHaveBeenLastCalledWith(2)
  await expect(fileArchive(ctx, config, [entry, { ...entry, status: 'scanning' }], progress)).rejects.toThrow(
    'unavailable',
  )
  expect(send).toHaveBeenCalledTimes(2)
  await expect(
    fileArchive(ctx, config, [entry, { ...entry, current_version_id: id }], progress),
  ).rejects.toThrow('DOCUMENT_MISMATCH')
})
it('pages personal archived materials before the exact cursor, restoring only a selected ID', async () => {
  const { ctx, responses, rpc } = fixture()
  const record = { id, archived_at: at, original_name: 'Test.txt' }
  responses.archived_personal_materials = [record]
  expect(await archivePage(ctx)).toEqual([record])
  await expect(archivePage(ctx, record)).rejects.toThrow('cursor')
  await restoreFile(ctx, record)
  expect(rpc).toHaveBeenLastCalledWith('restore_personal_material', { p_id: id })
})
it('checks intake PDF names and requests the exact pair through the gateway only', async () => {
  const { ctx, rpc } = fixture()
  const send = vi.fn().mockResolvedValue(new Response('unavailable', { status: 403 }))
  vi.stubGlobal('fetch', send)
  const options = { ...ctx, config, documentId: id, versionId: version }
  await expect(downloadIntakePdf({ ...options, name: 'Test.txt' })).rejects.toThrow('DOCUMENT_MISMATCH')
  await expect(downloadIntakePdf({ ...options, name: 'Test.pdf' })).rejects.toThrow('DOCUMENT_UNAVAILABLE')
  expect(rpc).not.toHaveBeenCalled()
  expect(send).toHaveBeenCalledOnce()
  expect(JSON.parse(send.mock.calls[0]![1].body)).toEqual({ action: 'download', id, version_id: version })
})
it('shares an authenticated fragment with no filter, session or file name', () => {
  expect(fileLink('https://example.invalid/files?q=test#foo', id)).toBe(
    'https://example.invalid/files#document=' + id,
  )
  expect(linkedFile('#document=' + id, actor)).toBe(id)
  expect(linkedFile('', id)).toBe(id)
  expect(() => linkedFile('#document=Test.txt')).toThrow()
})
it('sends bounded filters with the actor and preserves microseconds', async () => {
  const { ctx, rpc, responses } = fixture()
  const before = { at: '2026-03-01T00:00:00.123222Z', id: actor }
  expect((await discoverFiles(ctx, filters, before)).items).toEqual([row])
  expect(rpc).toHaveBeenCalledWith('document_discovery', {
    p_owner: actor,
    p_job: null,
    p_kind: 'material',
    p_search: 'Kurs',
    p_before_id: actor,
    p_before_at: before.at,
    p_folder: 'Privat',
    p_tag: 'ABC',
    p_limit: 40,
  })
  await expect(discoverFiles(ctx, filters, { at, id })).rejects.toThrow('cursor')
  responses.document_discovery = { items: [{ ...row, owner_id: id }], has_more: false, next_cursor: null }
  await expect(discoverFiles(ctx, filters)).rejects.toThrow('file_scope')
  responses.document_discovery = { items: [row], has_more: true, next_cursor: { id: actor, at } }
  await expect(discoverFiles(ctx, filters)).rejects.toThrow('file_cursor')
})
it('rejects stale renames, archive requests by other users, and swapped deep links', async () => {
  const { ctx, responses, rpc } = fixture()
  await expect(renameFile(ctx, { ...row, owner_id: id }, '', true)).rejects.toThrow('denied')
  await expect(renameFile(ctx, row, '../file', false)).rejects.toThrow()
  expect(rpc).not.toHaveBeenCalled()
  await expect(exactFile(ctx, actor)).rejects.toThrow('file_scope')
  responses.document_index = [{ ...row, current_version_id: actor }]
  await expect(renameFile(ctx, row, 'Test.pdf', false)).rejects.toThrow('changed')
  expect(rpc.mock.calls.every(([key]) => key === 'document_index')).toBe(true)
})
it('binds personal tags to the displayed revision', async () => {
  const { ctx, responses, rpc } = fixture()
  responses.save_document_organisation = { tags: ['ABC'], folder: 'Privat', version: 3 }
  await saveLabels(ctx, row, ' Privat ', [' ABC '])
  expect(rpc).toHaveBeenCalledExactlyOnceWith('save_document_organisation', {
    p_document_id: id,
    p_payload: { tags: ['ABC'], folder: 'Privat' },
    p_expected_version: 2,
  })
  await expect(saveLabels(ctx, row, '\u0000', ['ABC'])).rejects.toThrow()
})
it('rejects repeated historical rows and unclean or changed editions', async () => {
  const { ctx, responses } = fixture()
  responses.document_index = [selected]
  await expect(versions(ctx, id, 2)).rejects.toThrow('file_cursor')
  expect((await pinnedVersion(ctx, row, selected)).sha256).toBe(selected.sha256)
  responses.document_index = [{ ...selected, status: 'rejected' }]
  await expect(pinnedVersion(ctx, row, selected)).rejects.toThrow('changed')
  responses.document_index = [{ ...selected, sha256: 'a'.repeat(64) }]
  await expect(pinnedVersion(ctx, row, selected)).rejects.toThrow('changed')
})
it('reads exact application bytes and verifies historical digests', async () => {
  const { ctx } = fixture()
  const send = vi.fn().mockImplementation(async () => new Response('123'))
  vi.stubGlobal('fetch', send)
  const blob = await readDocument({
    ...ctx,
    config,
    documentId: id,
    ownerId: actor,
    expectedVersionId: version,
  })
  expect(await blob.text()).toBe('123')
  await expect(
    downloadVersion({
      ...ctx,
      config,
      documentId: id,
      versionId: version,
      name: 'Test.txt',
      sha256: selected.sha256,
    }),
  ).rejects.toThrow('DOCUMENT_MISMATCH')
  expect(JSON.parse(send.mock.calls[1]![1].body)).toEqual({ action: 'download', id, version_id: version })
})
it('requires explicit eligibility for job files and rejects a different selected job', async () => {
  const { ctx, responses } = fixture()
  const target = { ...row, scope: 'job_before' as const, job_id: version }
  expect(replacement({ ...ctx, permissions: [] }, target, false)).toBeUndefined()
  expect(replacement(ctx, { ...target, owner_id: id }, false)).toBeUndefined()
  expect(replacement(ctx, target, false)).toEqual({
    scope: 'job_before',
    kind: 'material',
    jobId: version,
    replaceId: id,
  })
  await expect(attachmentJobs({ ...ctx, permissions: [] }, '')).rejects.toThrow('denied')
  responses.job_picker = { items: [], has_more: false, next_cursor: null, selected: null }
  await expect(attachmentJobs(ctx, '', null, version)).rejects.toThrow('changed')
})
it('pins replacement ID, scope and job on the upload receipt', async () => {
  const { ctx } = fixture()
  const target = { scope: 'job_after' as const, jobId: version, kind: 'material' as const, replaceId: id }
  const send = vi
    .fn()
    .mockResolvedValueOnce(Response.json({ document: { ...row, scope: 'job_after', job_id: version } }))
    .mockResolvedValueOnce(Response.json({ document: { ...row, scope: 'job_after', job_id: actor } }))
  vi.stubGlobal('fetch', send)
  const file = new File(['abc'], 'Test.txt')
  const submit = () => uploadDocument(ctx.client, ctx.session, config, target, file, actor, ctx.signal)
  await submit()
  expect(Object.fromEntries(send.mock.calls[0]![1].body)).toEqual({
    scope: 'job_after',
    file,
    kind: 'material',
    job_id: version,
    replace_id: id,
    client_id: actor,
  })
  await expect(submit()).rejects.toThrow()
})
it('uploads assignment-submission and course-submission with exact fields and 10 MiB limit', async () => {
  const { ctx } = fixture()
  const { learningSubmissionMaxBytes, uploadFailure } = await import('../app/lib/document-upload')
  const send = vi
    .fn()
    .mockResolvedValueOnce(
      Response.json({
        document: { ...row, kind: 'participant_submission', uploaded_by: actor },
      }),
    )
    .mockResolvedValueOnce(
      Response.json({
        document: { ...row, kind: 'participant_submission', uploaded_by: actor },
      }),
    )
    .mockResolvedValueOnce(Response.json({ error: 'scan_rejected' }, { status: 422 }))
  vi.stubGlobal('fetch', send)
  const file = new File(['abc'], 'Test.pdf', { type: 'application/pdf' })
  await uploadDocument(
    ctx.client,
    ctx.session,
    config,
    { scope: 'assignment-submission', kind: 'participant_submission', runId: id, assignmentId: version },
    file,
    actor,
    ctx.signal,
  )
  expect(String(send.mock.calls[0]![0])).toContain('?mode=assignment-submission')
  expect(Array.from((send.mock.calls[0]![1].body as FormData).keys()).sort()).toEqual([
    'assignment_id',
    'client_id',
    'course_run_id',
    'file',
  ])
  await uploadDocument(
    ctx.client,
    ctx.session,
    config,
    { scope: 'course-submission', kind: 'participant_submission', runId: id },
    file,
    actor,
    ctx.signal,
  )
  expect(String(send.mock.calls[1]![0])).toContain('?mode=course-submission')
  expect(Array.from((send.mock.calls[1]![1].body as FormData).keys()).sort()).toEqual([
    'client_id',
    'course_run_id',
    'file',
  ])
  await expect(
    uploadDocument(
      ctx.client,
      ctx.session,
      config,
      { scope: 'course-submission', kind: 'participant_submission', runId: id },
      file,
      actor,
      ctx.signal,
    ),
  ).rejects.toThrow('scan_rejected')
  expect(uploadFailure(new Error('scan_rejected'))).toContain('Sicherheitsprüfung')
  const oversized = new File([new Uint8Array(learningSubmissionMaxBytes + 1)], 'Big.pdf', {
    type: 'application/pdf',
  })
  await expect(
    uploadDocument(
      ctx.client,
      ctx.session,
      config,
      { scope: 'course-submission', kind: 'participant_submission', runId: id },
      oversized,
      actor,
      ctx.signal,
    ),
  ).rejects.toThrow('file_size')
})
it('accepts participant_submission and assignment_confirmation courseDocument downloads', async () => {
  const { ctx } = fixture()
  const { downloadCourseDocument } = await import('../app/lib/document-download')
  const send = vi
    .fn()
    .mockResolvedValueOnce(new Response('pdf', { status: 403 }))
    .mockResolvedValueOnce(new Response('pdf', { status: 403 }))
  vi.stubGlobal('fetch', send)
  await expect(
    downloadCourseDocument({
      ...ctx,
      config,
      name: 'Abgabe.pdf',
      courseDocument: { kind: 'participant_submission', id, version_id: version },
    }),
  ).rejects.toThrow('DOCUMENT_UNAVAILABLE')
  expect(JSON.parse(send.mock.calls[0]![1].body)).toEqual({
    kind: 'participant_submission',
    id,
    version_id: version,
  })
  await expect(
    downloadCourseDocument({
      ...ctx,
      config,
      name: 'Bestaetigung.pdf',
      courseDocument: { kind: 'assignment_confirmation', id, locale: 'de' },
    }),
  ).rejects.toThrow('DOCUMENT_UNAVAILABLE')
  expect(JSON.parse(send.mock.calls[1]![1].body)).toEqual({
    kind: 'assignment_confirmation',
    id,
    locale: 'de',
  })
})
