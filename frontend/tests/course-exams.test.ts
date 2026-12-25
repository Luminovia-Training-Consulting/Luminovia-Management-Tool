import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  examGradeTemplateRows,
  exportTextExamGrades,
  filterExamDocuments,
  formatRemainingTime,
  importExamGrades,
  isExamConflictError,
  readAcademyExamPdfOptions,
  readExamGradeImport,
  readPublishedExamResults,
  readTextExamGradeImport,
  readTextExamState,
  readTimedExamState,
  removeExamPdf,
  resolveExamSubmissionTarget,
  resolveExamUploadTarget,
  runTextExamAction,
  saveExamGrades,
  saveExamSchedule,
  setExamExtraTime,
  setExamRequired,
  shareExamPdf,
  submitCourseExam,
  textExamGradeTemplateRows,
} from '../app/lib/course-exams'
import { parseWorkspace, type WorkspaceContext } from '../app/lib/course-workspace'
import { learningSubmissionMaxBytes, uploadDocument } from '../app/lib/document-upload'

const actor = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const run = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const docId = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const verId = 'eafc64db-de0d-44cc-af22-1318245cf84e'
const learnerId = '77777777-7777-4777-8777-777777777777'
const requestId = '88888888-8888-4888-8888-888888888888'
const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'local' }

function fixture() {
  const session = { access_token: 'local-fixture', user: { id: actor } } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const abortSignal = vi.fn()
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  const ctx: WorkspaceContext = { run, client, session, config, signal: new AbortController().signal }
  return { ctx, rpc, abortSignal }
}

function uploadResponse(kind: string) {
  return new Response(
    JSON.stringify({
      document: {
        id: docId,
        current_version_id: verId,
        status: 'clean',
        owner_id: actor,
        scope: 'personal',
        uploaded_by: actor,
        kind,
      },
    }),
    { status: 200, headers: { 'Content-Type': 'application/json' } },
  )
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('course workspace exams extension', () => {
  it('parses extended exams metadata and exposes ended flag while keeping minimal fixtures valid', () => {
    const parsed = parseWorkspace(
      {
        id: run,
        ended: true,
        lms_enabled: true,
        access: {
          manager: true,
          teacher: false,
          staff: true,
          client: false,
          learner: false,
          lms_enabled: true,
        },
        resources: [],
        exams: {
          required: true,
          version: 4,
          can_edit: true,
          documents: [
            {
              id: docId,
              name: 'Klausur.pdf',
              version_id: verId,
              version: 2,
              audience: 'students',
              can_remove: true,
            },
          ],
        },
      },
      run,
    )
    expect(parsed.ended).toBe(true)
    expect(parsed.exams?.version).toBe(4)
    expect(parsed.exams?.can_edit).toBe(true)
    expect(parsed.exams?.documents[0]?.audience).toBe('students')
    expect(parsed.exams?.documents[0]?.can_remove).toBe(true)
  })
})

describe('exam upload targets and helpers', () => {
  it('routes exam-submission, academy-student-exam, and academy-answer-key with exact query modes and form fields', async () => {
    const { ctx } = fixture()
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(uploadResponse('participant_submission'))
      .mockResolvedValueOnce(uploadResponse('material'))
      .mockResolvedValueOnce(uploadResponse('material'))
    vi.stubGlobal('fetch', fetchMock)

    const pdf = new File([new Uint8Array([1, 2, 3])], 'paper.pdf', { type: 'application/pdf' })
    await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      resolveExamSubmissionTarget(run),
      pdf,
      requestId,
      ctx.signal,
    )
    const [url1, init1] = fetchMock.mock.calls[0] as [URL, RequestInit]
    const form1 = init1.body as FormData
    expect(url1.searchParams.get('mode')).toBe('exam-submission')
    expect(form1.get('course_run_id')).toBe(run)
    expect(form1.get('client_id')).toBe(requestId)

    await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      resolveExamUploadTarget(run, 'students', true) as {
        scope: 'academy-student-exam'
        kind: 'material'
        targetId: string
      },
      pdf,
      requestId,
      ctx.signal,
    )
    const [url2, init2] = fetchMock.mock.calls[1] as [URL, RequestInit]
    expect(url2.searchParams.get('mode')).toBe('academy-student-exam')
    expect((init2.body as FormData).get('academy_course_id')).toBe(run)

    await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      resolveExamUploadTarget(run, 'exam_staff', true) as {
        scope: 'academy-answer-key'
        kind: 'material'
        targetId: string
      },
      pdf,
      requestId,
      ctx.signal,
    )
    const [url3, init3] = fetchMock.mock.calls[2] as [URL, RequestInit]
    expect(url3.searchParams.get('mode')).toBe('academy-answer-key')
    expect((init3.body as FormData).get('academy_course_id')).toBe(run)
  })

  it('rejects non-PDF, oversized, or replaceId academy exam uploads and surfaces scan_rejected', async () => {
    const { ctx } = fixture()
    const target = { scope: 'academy-student-exam' as const, kind: 'material' as const, targetId: run }
    await expect(
      uploadDocument(
        ctx.client,
        ctx.session,
        config,
        target,
        new File(['hello'], 'notes.txt'),
        requestId,
        ctx.signal,
      ),
    ).rejects.toThrow('file_type')
    await expect(
      uploadDocument(
        ctx.client,
        ctx.session,
        config,
        target,
        new File([new Uint8Array(learningSubmissionMaxBytes + 1)], 'big.pdf'),
        requestId,
        ctx.signal,
      ),
    ).rejects.toThrow('file_size')
    await expect(
      uploadDocument(
        ctx.client,
        ctx.session,
        config,
        { ...target, replaceId: docId },
        new File(['x'], 'ok.pdf'),
        requestId,
        ctx.signal,
      ),
    ).rejects.toThrow('upload_scope')

    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'scan_rejected' }), { status: 422 })),
    )
    await expect(
      uploadDocument(
        ctx.client,
        ctx.session,
        config,
        target,
        new File(['x'], 'bad.pdf'),
        requestId,
        ctx.signal,
      ),
    ).rejects.toThrow('scan_rejected')
  })

  it('filters exam documents by audience, required switch, and open window', () => {
    const docs = [
      { id: docId, name: 'Paper.pdf', version_id: verId, version: 1, audience: 'students' as const },
      { id: learnerId, name: 'Key.pdf', version_id: verId, version: 1, audience: 'exam_staff' as const },
    ]
    expect(
      filterExamDocuments(docs, {
        academy: true,
        required: true,
        isStaff: false,
        isLearner: true,
        canEdit: false,
        examPaperOpen: false,
      }),
    ).toEqual([])
    expect(
      filterExamDocuments(docs, {
        academy: true,
        required: true,
        isStaff: false,
        isLearner: true,
        canEdit: false,
        examPaperOpen: true,
      }).map((d) => d.name),
    ).toEqual(['Paper.pdf'])
    expect(
      filterExamDocuments(docs, {
        academy: true,
        required: false,
        isStaff: true,
        isLearner: false,
        canEdit: true,
      }).map((d) => d.name),
    ).toEqual(['Key.pdf'])
  })

  it('formats remaining time and detects revision conflicts', () => {
    const base = Date.parse('2026-12-25T10:00:00Z')
    expect(formatRemainingTime('2026-12-25T10:00:00Z', base).expired).toBe(true)
    expect(formatRemainingTime('2026-12-25T10:01:00Z', base).label).toBe('Noch 1 Min.')
    expect(formatRemainingTime('2026-12-25T12:30:00Z', base).label).toBe('Noch 2 Std. 30 Min.')
    expect(isExamConflictError({ code: 'PT409' })).toBe(true)
    expect(isExamConflictError({ code: '40001' })).toBe(true)
    expect(isExamConflictError({ code: '42501' })).toBe(false)
  })
})

describe('grade import parsers', () => {
  it('parses timed exam grade CSV rows and skips unchanged scores', async () => {
    const roster = [
      { participant_id: learnerId, name: 'Ada', score: null },
      { participant_id: docId, name: 'Grace', score: 80 },
    ]
    const template = examGradeTemplateRows(run, 3, roster, true)
    expect(template[1]).toEqual([run, '3', docId, 'Grace', '80'])
    const csv = [
      'course_id,exam_version,participant_id,name,score',
      `${run},3,${learnerId},Ada,92`,
      `${run},3,${docId},Grace,80`,
    ].join('\n')
    const preview = await readExamGradeImport(new File([csv], 'grades.csv'), run, 3, roster)
    expect(preview).toEqual([{ participant_id: learnerId, name: 'Ada', expected_score: null, score: 92 }])
  })

  it('parses text exam point CSV rows and rejects scores above question maximum', async () => {
    const roster = [{ learner_id: learnerId, name: 'Ada', draft: { revision: 2, points: [4, 5] } }]
    const template = textExamGradeTemplateRows(run, 1, 2, roster, true)
    expect(template[0]).toEqual([run, '1', learnerId, 'Ada', '2', '4', '5'])
    const okCsv = [
      'course_id,text_exam_revision,learner_id,name,draft_revision,points_1,points_2',
      `${run},1,${learnerId},Ada,2,8,9`,
    ].join('\n')
    const parsed = await readTextExamGradeImport(new File([okCsv], 'text.csv'), run, 1, [10, 10], roster)
    expect(parsed[0]?.request).toEqual({
      learner_id: learnerId,
      expected_revision: 2,
      points: [8, 9],
    })
    const badCsv = [
      'course_id,text_exam_revision,learner_id,name,draft_revision,points_1,points_2',
      `${run},1,${learnerId},Ada,2,11,9`,
    ].join('\n')
    await expect(
      readTextExamGradeImport(new File([badCsv], 'bad.csv'), run, 1, [10, 10], roster),
    ).rejects.toThrow()
  })
})

describe('exam RPC wrappers', () => {
  it('calls all timed exam and PDF RPCs with exact parameter names', async () => {
    const { ctx, rpc, abortSignal } = fixture()
    const examPayload = {
      title: 'Abschlussklausur',
      visible_from: '2026-12-20T09:00:00Z',
      starts_at: '2026-12-21T09:00:00Z',
      ends_at: '2026-12-21T11:00:00Z',
      pass_percent: 50,
      version: 1,
      required: true,
      published: false,
      open: true,
      grading_open: false,
      can_submit: true,
      can_grade: true,
      submitted_at: null,
      draft: null,
      rows: [],
    }
    abortSignal
      .mockResolvedValueOnce({ data: examPayload })
      .mockResolvedValueOnce({ data: { average: 85, results: [] } })
      .mockResolvedValueOnce({ data: { required: true, version: 2 } })
      .mockResolvedValueOnce({ data: [{ id: verId, name: 'Paper.pdf', version: 1 }] })
      .mockResolvedValueOnce({ data: docId })
      .mockResolvedValueOnce({ data: null })
      .mockResolvedValueOnce({ data: true })
      .mockResolvedValueOnce({ data: 3 })
      .mockResolvedValueOnce({ data: '2026-12-21T10:00:00Z' })
      .mockResolvedValueOnce({ data: true })
      .mockResolvedValueOnce({ data: 1 })

    expect((await readTimedExamState(ctx, run))?.title).toBe('Abschlussklausur')
    expect(rpc).toHaveBeenLastCalledWith('course_exam_state', { p_run_id: run })

    expect((await readPublishedExamResults(ctx, { run })).average).toBe(85)
    expect(rpc).toHaveBeenLastCalledWith('published_course_exam_results', {
      p_user_id: null,
      p_organisation_id: null,
      p_run_id: run,
    })

    await setExamRequired(ctx, run, true, 1)
    expect(rpc).toHaveBeenLastCalledWith('set_course_exam_required', {
      p_run_id: run,
      p_required: true,
      p_expected_version: 1,
    })

    expect(await readAcademyExamPdfOptions(ctx, run)).toHaveLength(1)
    expect(rpc).toHaveBeenLastCalledWith('academy_student_exam_pdf_options', { p_run_id: run })

    expect(await shareExamPdf(ctx, run, verId, 'students')).toBe(docId)
    expect(rpc).toHaveBeenLastCalledWith('share_course_exam_pdf', {
      p_run_id: run,
      p_version_id: verId,
      p_audience: 'students',
    })

    await removeExamPdf(ctx, run, docId)
    expect(rpc).toHaveBeenLastCalledWith('remove_course_exam_pdf', {
      p_run_id: run,
      p_exam_id: docId,
    })

    await saveExamSchedule(ctx, run, {
      title: 'Abschlussklausur',
      visible_from: '2026-12-20T09:00:00Z',
      starts_at: '2026-12-21T09:00:00Z',
      ends_at: '2026-12-21T11:00:00Z',
      pass_percent: 50,
      version: 1,
    })
    expect(rpc).toHaveBeenLastCalledWith('save_course_exam_schedule', {
      p_run_id: run,
      p_title: 'Abschlussklausur',
      p_visible_from: '2026-12-20T09:00:00Z',
      p_starts_at: '2026-12-21T09:00:00Z',
      p_ends_at: '2026-12-21T11:00:00Z',
      p_pass_percent: 50,
      p_version: 1,
    })

    expect(await setExamExtraTime(ctx, run, learnerId, 30, 2)).toBe(3)
    expect(rpc).toHaveBeenLastCalledWith('set_course_exam_extra_time', {
      p_run_id: run,
      p_participant_id: learnerId,
      p_extra_minutes: 30,
      p_expected_revision: 2,
    })

    expect(await submitCourseExam(ctx, run, verId)).toBe('2026-12-21T10:00:00Z')
    expect(rpc).toHaveBeenLastCalledWith('submit_course_exam', {
      p_run_id: run,
      p_version_id: verId,
    })

    await saveExamGrades(ctx, run, { [learnerId]: 88 }, 1, true)
    expect(rpc).toHaveBeenLastCalledWith('save_course_exam_grades', {
      p_run_id: run,
      p_scores: { [learnerId]: 88 },
      p_version: 1,
      p_publish: true,
    })

    expect(
      await importExamGrades(ctx, run, 1, [{ participant_id: learnerId, expected_score: null, score: 88 }]),
    ).toBe(1)
    expect(rpc).toHaveBeenLastCalledWith('import_course_exam_grades', {
      p_run_id: run,
      p_version: 1,
      p_rows: [{ participant_id: learnerId, expected_score: null, score: 88 }],
    })
  })

  it('calls native text exam RPCs and rejects drifting export snapshots', async () => {
    const { ctx, rpc, abortSignal } = fixture()
    abortSignal
      .mockResolvedValueOnce({
        data: {
          now: '2026-12-25T10:00:00Z',
          staff: true,
          can_write: true,
          can_author: true,
          head_revision: 1,
          versions: [],
          exam: null,
          submissions: [],
          has_more: false,
          attempt: null,
          review: null,
        },
      })
      .mockResolvedValueOnce({ data: 2 })
      .mockResolvedValueOnce({
        data: { as_of: '2026-12-25T10:00:00Z', next: learnerId, rows: [] },
      })
      .mockResolvedValueOnce({
        data: { as_of: '2026-12-25T10:05:00Z', next: null, rows: [] },
      })

    await readTextExamState(ctx, run, { offset: 25 })
    expect(rpc).toHaveBeenLastCalledWith('course_text_exam', {
      p_run_id: run,
      p_revision: null,
      p_learner_id: null,
      p_offset: 25,
    })

    expect(
      await runTextExamAction(ctx, run, {
        p_action: 'publish',
        p_revision: null,
        p_expected: 1,
        p_payload: {},
      }),
    ).toBe(2)
    expect(rpc).toHaveBeenLastCalledWith('course_text_exam_action', {
      p_run_id: run,
      p_action: 'publish',
      p_revision: null,
      p_expected: 1,
      p_payload: {},
    })

    await expect(exportTextExamGrades(ctx, run, 1)).rejects.toThrow('export_cursor_changed')
  })
})
