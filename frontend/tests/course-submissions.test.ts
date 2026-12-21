import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  downloadCourseSubmission,
  readCourseSubmissions,
  setCourseSubmissionsEnabled,
  uploadCourseSubmissionFile,
  withdrawCourseSubmission,
} from '../app/lib/course-submissions'
import { parseWorkspace } from '../app/lib/course-workspace'

const actor = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const run = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const versionId = 'd1000000-0000-4000-8000-000000000001'
const docId = 'e1000000-0000-4000-8000-000000000001'
const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'local' }

const entry = {
  version_id: versionId,
  name: 'Aufsatz.pdf',
  size_bytes: 1024,
  submitted_at: '2026-03-01T10:00:00.000Z',
  participant: 'Lernende Person',
  can_withdraw: true,
}

const page = {
  enabled: true,
  can_manage: true,
  can_upload: false,
  next: null,
  entries: [entry],
}

function makeRoom(role: 'manager' | 'client' | 'learner') {
  return parseWorkspace(
    {
      id: run,
      lms_enabled: true,
      access: {
        teacher: false,
        manager: role === 'manager',
        client: role === 'client',
        learner: role === 'learner',
        staff: role === 'manager',
        lms_enabled: true,
      },
      resources: [],
      time_zone: 'Europe/Berlin',
    },
    run,
  )
}

function fixture(data: unknown = page) {
  const session = { access_token: 'tok', user: { id: actor } } as Session
  const abortSignal = vi.fn().mockResolvedValue({ data })
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
  } as unknown as SupabaseClient
  const ctx = { run, client, session, config, signal: new AbortController().signal }
  return { ctx, rpc, abortSignal }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('course submissions', () => {
  it('reads cursor-paginated entries and rejects duplicate version IDs', async () => {
    const { ctx, rpc, abortSignal } = fixture(page)
    const managerRoom = makeRoom('manager')
    expect(await readCourseSubmissions(ctx, managerRoom, versionId)).toEqual(page)
    expect(rpc).toHaveBeenCalledWith('course_submissions', { p_run_id: run, p_after: versionId })

    abortSignal.mockResolvedValueOnce({ data: { ...page, entries: [entry, entry] } })
    await expect(readCourseSubmissions(ctx, managerRoom)).rejects.toThrow('scope')
  })

  it('allows only manager and client to toggle intake and validates withdraw receipt', async () => {
    const { ctx, rpc, abortSignal } = fixture(true)
    await expect(setCourseSubmissionsEnabled(ctx, makeRoom('learner'), true)).rejects.toThrow('denied')
    expect(rpc).not.toHaveBeenCalled()

    abortSignal.mockResolvedValueOnce({ data: false })
    expect(await setCourseSubmissionsEnabled(ctx, makeRoom('client'), false)).toBe(false)
    expect(rpc).toHaveBeenLastCalledWith('set_course_submissions', { p_run_id: run, p_enabled: false })

    abortSignal.mockResolvedValueOnce({ data: true })
    expect(await withdrawCourseSubmission(ctx, makeRoom('manager'), versionId)).toBe(true)
    expect(rpc).toHaveBeenLastCalledWith('withdraw_course_submission', {
      p_run_id: run,
      p_version_id: versionId,
    })
  })

  it('uploads learner submissions via course-submission mode and downloads via participant_submission', async () => {
    const { ctx } = fixture()
    const send = vi
      .fn()
      .mockResolvedValueOnce(
        Response.json({
          document: {
            id: docId,
            current_version_id: versionId,
            status: 'clean',
            owner_id: actor,
            uploaded_by: actor,
            scope: 'personal',
            kind: 'participant_submission',
          },
        }),
      )
      .mockResolvedValueOnce(new Response('pdf-bytes'))
    vi.stubGlobal('fetch', send)

    const file = new File(['abc'], 'Aufsatz.pdf', { type: 'application/pdf' })
    await expect(uploadCourseSubmissionFile(ctx, makeRoom('manager'), file, docId)).rejects.toThrow('denied')
    expect(await uploadCourseSubmissionFile(ctx, makeRoom('learner'), file, docId)).toBe(versionId)
    expect(String(send.mock.calls[0]![0])).toContain('?mode=course-submission')
    const form = send.mock.calls[0]![1].body as FormData
    expect(Array.from(form.keys()).sort()).toEqual(['client_id', 'course_run_id', 'file'])

    const click = vi.fn()
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:mock')
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
    vi.stubGlobal('document', {
      createElement: vi.fn(() => ({ click, remove: vi.fn() })),
      body: { append: vi.fn() },
    })
    await downloadCourseSubmission(ctx, makeRoom('learner'), entry)
    expect(String(send.mock.calls[1]![0])).toBe(
      'https://example.invalid/backend/functions/v1/course-documents',
    )
    expect(JSON.parse(send.mock.calls[1]![1].body)).toEqual({
      kind: 'participant_submission',
      id: run,
      version_id: versionId,
    })
    expect(click).toHaveBeenCalledOnce()
  })
})
