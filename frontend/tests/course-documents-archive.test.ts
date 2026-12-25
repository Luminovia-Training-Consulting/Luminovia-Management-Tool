// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { uploadDocument } from '../app/lib/document-upload'
import { downloadCourseDocument, readCourseArchive } from '../app/lib/document-download'
import { coursePackageDigest } from '../shared/courses/course-package-archive'

const actorId = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const docId = '11111111-1111-4111-8111-111111111111'
const verId = '22222222-2222-4222-8222-222222222222'
const reqId = '33333333-3333-4333-8333-333333333333'
const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'pk' }

function makeClient() {
  const session = { user: { id: actorId }, access_token: 'tok-1' } as Session
  const client = {
    auth: {
      getSession: vi.fn().mockResolvedValue({ data: { session }, error: null }),
    },
  } as unknown as SupabaseClient
  return { client, session }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('archive uploads and course/wiki document downloads', () => {
  it('uploads SCORM and H5P archives with exact multipart fields and handles scan_rejected', async () => {
    const { client, session } = makeClient()
    const signal = new AbortController().signal

    await expect(
      uploadDocument(
        client,
        session,
        config,
        { scope: 'scorm-package', kind: 'scorm_package', runId },
        new File(['PK\x03\x04bad'], 'bad.pdf'),
        reqId,
        signal,
      ),
    ).rejects.toThrow('file_type')

    const fetchMock = vi.fn(async (url: URL | string, init?: RequestInit) => {
      const targetUrl = String(url)
      if (targetUrl.includes('mode=scorm-package')) {
        const form = init?.body as FormData
        expect([...form.keys()].sort()).toEqual(['client_id', 'file', 'scorm_course_id'])
        expect(form.get('scorm_course_id')).toBe(runId)
        return new Response(
          JSON.stringify({
            document: {
              id: docId,
              current_version_id: verId,
              status: 'clean',
              owner_id: actorId,
              uploaded_by: actorId,
              scope: 'personal',
              kind: 'scorm_package',
            },
          }),
          { status: 200 },
        )
      }
      return new Response(JSON.stringify({ error: 'scan_rejected' }), { status: 422 })
    })
    vi.stubGlobal('fetch', fetchMock)

    const uploaded = await uploadDocument(
      client,
      session,
      config,
      { scope: 'scorm-package', kind: 'scorm_package', runId },
      new File(['PK\x03\x04data'], 'lesson.zip'),
      reqId,
      signal,
    )
    expect(uploaded.current_version_id).toBe(verId)

    await expect(
      uploadDocument(
        client,
        session,
        config,
        { scope: 'h5p-package', kind: 'h5p_package', runId },
        new File(['PK\x03\x04data'], 'quiz.h5p'),
        reqId,
        signal,
      ),
    ).rejects.toThrow('scan_rejected')
  })

  it('downloads wiki_resource from course-documents and verified H5P/SCORM archives from files', async () => {
    const { client, session } = makeClient()
    const payload = new Uint8Array([80, 75, 3, 4, 1, 2, 3])
    const sha256 = await coursePackageDigest(payload.buffer)

    const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
    const fetchMock = vi.fn<typeof fetch>(async () => new Response(payload, { status: 200 }))
    vi.stubGlobal('fetch', fetchMock)

    await downloadCourseDocument({
      client,
      session,
      config,
      signal: new AbortController().signal,
      name: 'wiki.pdf',
      courseDocument: { kind: 'wiki_resource', id: docId },
    })
    expect(String(fetchMock.mock.calls[0]?.[0])).toBe(
      'https://example.invalid/backend/functions/v1/course-documents',
    )
    expect(JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body))).toEqual({
      kind: 'wiki_resource',
      id: docId,
    })
    expect(clickSpy).toHaveBeenCalledTimes(1)

    const archive = await readCourseArchive({
      client,
      session,
      config,
      signal: new AbortController().signal,
      archiveFormat: 'h5p',
      runId,
      versionId: verId,
      name: 'quiz.h5p',
      sha256,
    })
    expect(String(fetchMock.mock.calls[1]?.[0])).toBe(
      'https://example.invalid/backend/functions/v1/files?mode=h5p-download',
    )
    expect(JSON.parse(String(fetchMock.mock.calls[1]?.[1]?.body))).toEqual({
      action: 'course_h5p_download',
      run_id: runId,
      version_id: verId,
    })
    expect(new Uint8Array(await archive.arrayBuffer())).toEqual(payload)
  })
})
