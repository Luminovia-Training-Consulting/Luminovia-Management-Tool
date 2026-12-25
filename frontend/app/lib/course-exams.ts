import { z } from 'zod'
import { AttendanceImportError, readSpreadsheetCsv } from '../../shared/operations/table-csv'
import { readTableJson } from '../../shared/operations/table-json'
import { courseRpc } from './course-request'
import type { NativeRpcArgs } from './scoped-rpc'
import { downloadCsv } from './csv-export'
import { uploadDocument } from './document-upload'
import { assertCurrent } from './portal-setup'
import type { CourseWorkspace, WorkspaceContext } from './course-workspace'

const uuid = z.uuid()
const revision = z.int().positive()
const expectedVersion = z.int().min(0).max(999_999_999)
const examInstant = z.iso.datetime({ offset: true })

export const examScore = z.int().min(0).max(100)
export const examExtraMinutes = z.int().min(0).max(480)
export const maxExamGradeImportRows = 200
export const academyExamPdfMaxBytes = 10 * 1024 * 1024

export const examAudienceSchema = z.enum(['students', 'exam_staff'])
export type ExamAudience = z.infer<typeof examAudienceSchema>

export const timedExamSchema = z.object({
  title: z.string(),
  visible_from: examInstant,
  starts_at: examInstant,
  ends_at: examInstant,
  pass_percent: examScore,
  version: z.int(),
  required: z.boolean(),
  published: z.boolean(),
  open: z.boolean(),
  grading_open: z.boolean(),
  can_submit: z.boolean(),
  student_paper_available: z.boolean().nullable().optional(),
  can_grade: z.boolean(),
  can_set_extra_time: z.boolean().optional(),
  learner_ends_at: examInstant.nullable().optional(),
  submitted_at: examInstant.nullable(),
  draft: z.object({ version_id: uuid, name: z.string() }).nullable(),
  rows: z.array(
    z.object({
      participant_id: uuid,
      name: z.string(),
      submitted_at: examInstant.nullable(),
      version_id: uuid.nullable(),
      file_name: z.string().nullable(),
      score: examScore.nullable(),
      grade_import_eligible: z.boolean().nullish(),
      time_allowance: z
        .object({
          extra_minutes: examExtraMinutes,
          revision: z.int().nonnegative(),
        })
        .nullable()
        .optional(),
    }),
  ),
})
export type TimedExam = z.infer<typeof timedExamSchema>

export const timedExamNavigationSchema = z.strictObject({
  required: z.boolean(),
  published: z.boolean(),
  open: z.boolean(),
  can_grade: z.boolean(),
  has_rows: z.boolean(),
})
export type TimedExamNavigation = z.infer<typeof timedExamNavigationSchema>

export const examResultsSchema = z.object({
  average: z.number().nullable(),
  results: z.array(
    z.object({
      run_id: uuid,
      course: z.string(),
      title: z.string(),
      score: examScore,
      passed: z.boolean(),
      published_at: examInstant,
    }),
  ),
})
export type ExamResults = z.infer<typeof examResultsSchema>

export const examGradeImportRowSchema = z.strictObject({
  participant_id: uuid,
  expected_score: examScore.nullable(),
  score: examScore,
})
export type ExamGradeImportRow = z.infer<typeof examGradeImportRowSchema>

export const examGradeImportRequestSchema = z.strictObject({
  p_run_id: uuid,
  p_version: revision,
  p_rows: z.array(examGradeImportRowSchema).min(1).max(maxExamGradeImportRows),
})
export const examGradeImportCountSchema = z.int().min(1).max(maxExamGradeImportRows)

export const academyExamPdfOptionSchema = z.object({
  id: uuid,
  name: z.string(),
  version: z.int().positive(),
})
export type AcademyExamPdfOption = z.infer<typeof academyExamPdfOptionSchema>

const textQuestionSchema = z.strictObject({
  prompt: z.string().trim().min(1).max(2000),
  max_points: z.int().min(1).max(999),
})
const textAnswersSchema = z.array(z.string().max(4000)).min(1).max(20)
const reviewPointsSchema = z.array(z.int().min(0).max(999)).min(1).max(20)

export const textExamDraftSchema = z.strictObject({
  title: z.string().trim().min(1).max(160),
  opens_at: examInstant,
  closes_at: examInstant,
  pass_percent: z.int().min(1).max(100),
  second_reviewer_required: z.boolean().optional(),
  questions: z.array(textQuestionSchema).min(1).max(20),
})
export type TextExamDraftInput = z.infer<typeof textExamDraftSchema>

const textExamPaperSchema = textExamDraftSchema.extend({
  revision,
  deadline: examInstant,
  published_at: examInstant.nullable(),
  questions: textExamDraftSchema.shape.questions.nullable(),
})
export type TextExamPaper = z.infer<typeof textExamPaperSchema>

const textExamCandidateSchema = z.strictObject({
  learner_id: uuid,
  name: z.string().nullable(),
  submitted_at: examInstant,
  review_state: z.enum(['ungraded', 'draft', 'released']),
  import_draft: z
    .strictObject({
      revision: expectedVersion,
      points: reviewPointsSchema.nullable(),
    })
    .nullish(),
})
export type TextExamCandidate = z.infer<typeof textExamCandidateSchema>

const textExamAllowanceSchema = z.strictObject({
  learner_id: uuid,
  name: z.string().nullable(),
  revision: expectedVersion,
  extra_minutes: examExtraMinutes,
})
export type TextExamAllowance = z.infer<typeof textExamAllowanceSchema>

export const textExamReviewSchema = z.strictObject({
  revision,
  points: reviewPointsSchema,
  feedback: z.string().max(4000),
  released_at: examInstant.nullable(),
  score: z.int().nonnegative(),
  max_points: z.int().positive(),
  passed: z.boolean(),
  can_release: z.boolean().optional(),
})
export type TextExamReview = z.infer<typeof textExamReviewSchema>

export const textExamAttemptSchema = z.strictObject({
  revision,
  answers: textAnswersSchema,
  submitted_at: examInstant.nullable(),
})
export type TextExamAttempt = z.infer<typeof textExamAttemptSchema>

export const textExamStateSchema = z.strictObject({
  now: examInstant,
  staff: z.boolean(),
  can_write: z.boolean(),
  can_author: z.boolean(),
  head_revision: expectedVersion.nullable(),
  versions: z.array(textExamPaperSchema.pick({ revision: true, title: true, published_at: true })),
  exam: textExamPaperSchema.nullable(),
  submissions: z.array(textExamCandidateSchema).max(25),
  time_allowances: z
    .strictObject({ rows: z.array(textExamAllowanceSchema).max(25), has_more: z.boolean() })
    .nullish(),
  has_more: z.boolean(),
  attempt: textExamAttemptSchema.nullable(),
  review: textExamReviewSchema.nullable(),
})
export type TextExamState = z.infer<typeof textExamStateSchema>

export const textExamExportPageSchema = z.strictObject({
  as_of: examInstant,
  next: uuid.nullable(),
  rows: z
    .array(
      z.strictObject({
        learner_id: uuid,
        name: z.string().nullable(),
        submitted_at: examInstant,
        grade_revision: revision,
        score: z.int().nonnegative(),
        max_points: z.int().positive(),
        passed: z.boolean(),
        released_at: examInstant,
      }),
    )
    .max(100),
})

export const textExamImportRowSchema = z.strictObject({
  learner_id: uuid,
  expected_revision: expectedVersion,
  points: reviewPointsSchema,
})
export type TextExamImportRow = z.infer<typeof textExamImportRowSchema>

const commandBase = { p_run_id: uuid, p_expected: expectedVersion }
const targetLearner = z.strictObject({ learner_id: uuid })

export const textExamCommandSchema = z.discriminatedUnion('p_action', [
  z.strictObject({
    ...commandBase,
    p_revision: z.null(),
    p_action: z.literal('save_exam'),
    p_payload: textExamDraftSchema,
  }),
  z.strictObject({
    ...commandBase,
    p_revision: z.null(),
    p_action: z.literal('publish'),
    p_payload: z.strictObject({}),
  }),
  z.strictObject({
    ...commandBase,
    p_revision: revision,
    p_action: z.literal('set_extra_time'),
    p_payload: targetLearner.extend({ extra_minutes: examExtraMinutes }),
  }),
  z.strictObject({
    ...commandBase,
    p_revision: revision,
    p_action: z.literal('save_answers'),
    p_payload: z.strictObject({ answers: textAnswersSchema }),
  }),
  z.strictObject({
    ...commandBase,
    p_revision: revision,
    p_action: z.literal('submit'),
    p_payload: z.strictObject({ answers: textAnswersSchema }),
  }),
  z.strictObject({
    ...commandBase,
    p_revision: revision,
    p_action: z.literal('save_review'),
    p_payload: targetLearner.extend({
      points: reviewPointsSchema,
      feedback: z.string().max(4000),
    }),
  }),
  z.strictObject({
    ...commandBase,
    p_expected: z.literal(0),
    p_revision: revision,
    p_action: z.literal('import_reviews'),
    p_payload: z.strictObject({ rows: z.array(textExamImportRowSchema).min(1).max(25) }),
  }),
  z.strictObject({
    ...commandBase,
    p_revision: revision,
    p_action: z.literal('release'),
    p_payload: targetLearner,
  }),
])
export type TextExamCommand = z.infer<typeof textExamCommandSchema>
export type TextExamActionPayload = Omit<TextExamCommand, 'p_run_id'>

export const examGradeImportHeaders = [
  'course_id',
  'exam_version',
  'participant_id',
  'name',
  'score',
] as const

export type ExamGradeCandidate = Pick<TimedExam['rows'][number], 'name' | 'participant_id' | 'score'>

export type TextExamGradeCandidate = {
  learner_id: string
  name: string | null
  draft: { revision: number; points: number[] | null }
}

export type ExamDocument = NonNullable<CourseWorkspace['exams']>['documents'][number]

export function isExamConflictError(error: unknown): boolean {
  if (!error || typeof error !== 'object') return false
  const code = 'code' in error ? error.code : undefined
  return code === 'PT409' || code === '40001'
}

export function resolveExamUploadTarget(runId: string, audience: ExamAudience, academy: boolean) {
  if (!academy) return { scope: 'personal' as const, kind: 'material' as const }
  return audience === 'exam_staff'
    ? { scope: 'academy-answer-key' as const, kind: 'material' as const, targetId: runId }
    : { scope: 'academy-student-exam' as const, kind: 'material' as const, targetId: runId }
}

export function resolveExamSubmissionTarget(runId: string) {
  return { scope: 'exam-submission' as const, kind: 'participant_submission' as const, runId }
}

export function filterExamDocuments(
  docs: readonly ExamDocument[],
  options: {
    academy: boolean
    required: boolean
    isStaff: boolean
    isLearner: boolean
    canEdit: boolean
    examPaperOpen?: boolean
  },
): ExamDocument[] {
  const visible = options.academy
    ? docs.filter((item) =>
        (item.audience ?? 'students') === 'students' ? options.required : options.isStaff,
      )
    : [...docs]
  if (options.isLearner && !options.canEdit && options.examPaperOpen === false) {
    return visible.filter((item) => (item.audience ?? 'students') !== 'students')
  }
  return visible
}

export function formatRemainingTime(deadlineIso: string, nowMs: number) {
  const remainingMs = Date.parse(deadlineIso) - nowMs
  if (!Number.isFinite(remainingMs) || remainingMs <= 0) {
    return { expired: true, minutes: 0, label: 'Abgabefrist erreicht' }
  }
  const minutes = Math.ceil(remainingMs / 60_000)
  if (minutes >= 120) {
    const hours = Math.floor(minutes / 60)
    const rest = minutes % 60
    return {
      expired: false,
      minutes,
      label: rest ? `Noch ${hours} Std. ${rest} Min.` : `Noch ${hours} Std.`,
    }
  }
  return {
    expired: false,
    minutes,
    label: minutes === 1 ? 'Noch 1 Min.' : `Noch ${minutes} Min.`,
  }
}

export async function readGradeSpreadsheet(file: File, headers: readonly string[]) {
  const lower = file.name.toLowerCase()
  if (lower.endsWith('.json')) return readTableJson(file, headers)
  if (lower.endsWith('.xlsx')) {
    return (await import('../../shared/operations/table-xlsx')).readSpreadsheetXlsx(file, headers)
  }
  return readSpreadsheetCsv(file, headers)
}

export function examGradeTemplateRows(
  run: string,
  version: number,
  rows: readonly ExamGradeCandidate[],
  includeScores = false,
): string[][] {
  return rows.map(({ participant_id, name, score }) => [
    run,
    String(version),
    participant_id,
    name,
    includeScores ? String(score ?? '') : '',
  ])
}

export async function readExamGradeImport(
  file: File,
  run: string,
  version: number,
  roster: readonly ExamGradeCandidate[],
): Promise<Array<ExamGradeImportRow & { name: string }>> {
  const records = await readGradeSpreadsheet(file, examGradeImportHeaders)
  const candidates = new Map(roster.map((candidate) => [candidate.participant_id, candidate]))
  const seen = new Set<string>()
  const preview: Array<ExamGradeImportRow & { name: string }> = []
  for (const { rowNumber, columns } of records) {
    const course = columns[0] ?? ''
    const examVersion = columns[1] ?? ''
    const participant = columns[2] ?? ''
    const proposed = columns[4] ?? ''
    const candidate = candidates.get(participant)
    if (course !== run || examVersion !== String(version) || !candidate || seen.has(participant)) {
      throw new AttendanceImportError(rowNumber)
    }
    seen.add(participant)
    if (!proposed) continue
    if (!/^(100|[0-9]{1,2})$/.test(proposed)) throw new AttendanceImportError(rowNumber)
    const score = Number(proposed)
    if (candidate.score !== score) {
      preview.push({
        participant_id: participant,
        name: candidate.name,
        expected_score: candidate.score,
        score,
      })
    }
  }
  return preview
}

export function textExamGradeHeaders(questionCount: number): string[] {
  return [
    'course_id',
    'text_exam_revision',
    'learner_id',
    'name',
    'draft_revision',
    ...Array.from({ length: questionCount }, (_, index) => `points_${index + 1}`),
  ]
}

export function textExamGradeTemplateRows(
  course: string,
  examRevision: number,
  questionCount: number,
  candidates: readonly TextExamGradeCandidate[],
  includeScores = false,
): string[][] {
  return candidates.map(({ learner_id, name, draft }) => [
    course,
    String(examRevision),
    learner_id,
    name ?? '',
    String(draft.revision),
    ...Array.from({ length: questionCount }, (_, i) =>
      includeScores ? String(draft.points?.[i] ?? '') : '',
    ),
  ])
}

export async function readTextExamGradeImport(
  file: File,
  course: string,
  examRevision: number,
  maxima: readonly number[],
  candidates: readonly TextExamGradeCandidate[],
): Promise<Array<{ candidate: TextExamGradeCandidate; request: TextExamImportRow }>> {
  const source = await readGradeSpreadsheet(file, textExamGradeHeaders(maxima.length))
  const roster = new Map(candidates.map((person) => [person.learner_id, person]))
  const seen = new Set<string>()
  const changes: Array<{ candidate: TextExamGradeCandidate; request: TextExamImportRow }> = []
  for (const { rowNumber, columns } of source) {
    const runId = columns[0] ?? ''
    const rowRevision = columns[1] ?? ''
    const learnerId = columns[2] ?? ''
    const draftRevision = columns[4] ?? ''
    const cells = columns.slice(5)
    const candidate = roster.get(learnerId)
    if (!candidate || runId !== course || rowRevision !== String(examRevision) || seen.has(learnerId)) {
      throw new AttendanceImportError(rowNumber)
    }
    seen.add(learnerId)
    if (!cells.some(Boolean)) continue
    if (
      draftRevision !== String(candidate.draft.revision) ||
      cells.length !== maxima.length ||
      cells.some((cell, index) => !/^(0|[1-9][0-9]{0,2})$/.test(cell) || Number(cell) > (maxima[index] ?? -1))
    ) {
      throw new AttendanceImportError(rowNumber)
    }
    const points = cells.map(Number)
    if (candidate.draft.points?.every((mark, index) => mark === points[index])) continue
    changes.push({
      candidate,
      request: {
        learner_id: learnerId,
        expected_revision: candidate.draft.revision,
        points,
      },
    })
  }
  return changes
}

export async function readTimedExamState(ctx: WorkspaceContext, run: string): Promise<TimedExam | null> {
  const data = await courseRpc(ctx, 'course_exam_state', { p_run_id: uuid.parse(run) })
  return timedExamSchema.nullable().parse(data)
}

export async function readTimedExamNavigation(
  ctx: WorkspaceContext,
  run: string,
): Promise<TimedExamNavigation | null> {
  const data = await courseRpc(ctx, 'course_exam_state', {
    p_run_id: uuid.parse(run),
    p_projection: 'navigation',
  })
  return timedExamNavigationSchema.nullable().parse(data)
}

export async function readPublishedExamResults(
  ctx: WorkspaceContext,
  options: { participant?: string; organisation?: string; run?: string } = {},
): Promise<ExamResults> {
  const args: NativeRpcArgs<'published_course_exam_results'> = {
    p_user_id: options.participant ? uuid.parse(options.participant) : null,
    p_organisation_id: options.organisation ? uuid.parse(options.organisation) : null,
    ...(options.run ? { p_run_id: uuid.parse(options.run) } : {}),
  }
  const data = await courseRpc(ctx, 'published_course_exam_results', args)
  return examResultsSchema.parse(data)
}

export async function setExamRequired(
  ctx: WorkspaceContext,
  run: string,
  required: boolean,
  expected: number,
): Promise<{ required: boolean; version: number }> {
  const data = await courseRpc(ctx, 'set_course_exam_required', {
    p_run_id: uuid.parse(run),
    p_required: required,
    p_expected_version: z.int().nonnegative().parse(expected),
  })
  const parsed = z.object({ required: z.boolean(), version: z.int().nonnegative() }).parse(data)
  if (parsed.required !== required || parsed.version !== expected + 1) throw new Error('unconfirmed')
  return parsed
}

export async function readAcademyExamPdfOptions(
  ctx: WorkspaceContext,
  run: string,
): Promise<AcademyExamPdfOption[]> {
  const data = await courseRpc(ctx, 'academy_student_exam_pdf_options', { p_run_id: uuid.parse(run) })
  return z.array(academyExamPdfOptionSchema).parse(data)
}

export async function shareExamPdf(
  ctx: WorkspaceContext,
  run: string,
  versionId: string,
  audience: ExamAudience,
): Promise<string> {
  const data = await courseRpc(ctx, 'share_course_exam_pdf', {
    p_run_id: uuid.parse(run),
    p_version_id: uuid.parse(versionId),
    p_audience: examAudienceSchema.parse(audience),
  })
  return uuid.parse(data)
}

export async function removeExamPdf(ctx: WorkspaceContext, run: string, examId: string): Promise<void> {
  await courseRpc(ctx, 'remove_course_exam_pdf', {
    p_run_id: uuid.parse(run),
    p_exam_id: uuid.parse(examId),
  })
}

export async function uploadExamPdf(
  ctx: WorkspaceContext,
  run: string,
  file: File,
  clientId: string,
  audience: ExamAudience,
  academy: boolean,
): Promise<string> {
  if (
    !file.name.toLowerCase().endsWith('.pdf') ||
    file.size < 1 ||
    (academy ? file.size > academyExamPdfMaxBytes : file.type !== '' && file.type !== 'application/pdf')
  ) {
    throw new Error('pdf_required')
  }
  const uploaded = await uploadDocument(
    ctx.client,
    ctx.session,
    ctx.config,
    resolveExamUploadTarget(run, audience, academy),
    file,
    clientId,
    ctx.signal,
  )
  return uploaded.current_version_id
}

export async function saveExamSchedule(
  ctx: WorkspaceContext,
  run: string,
  input: {
    title: string
    visible_from: string
    starts_at: string
    ends_at: string
    pass_percent: number
    version: number
  },
): Promise<void> {
  const data = await courseRpc(ctx, 'save_course_exam_schedule', {
    p_run_id: uuid.parse(run),
    p_title: z.string().trim().min(1).max(160).parse(input.title),
    p_visible_from: examInstant.parse(input.visible_from),
    p_starts_at: examInstant.parse(input.starts_at),
    p_ends_at: examInstant.parse(input.ends_at),
    p_pass_percent: examScore.parse(input.pass_percent),
    p_version: z.int().nonnegative().parse(input.version),
  })
  if (data !== true) throw new Error('unconfirmed')
}

export async function setExamExtraTime(
  ctx: WorkspaceContext,
  run: string,
  participantId: string,
  extraMinutes: number,
  expectedRevision: number,
): Promise<number> {
  const data = await courseRpc(ctx, 'set_course_exam_extra_time', {
    p_run_id: uuid.parse(run),
    p_participant_id: uuid.parse(participantId),
    p_extra_minutes: examExtraMinutes.parse(extraMinutes),
    p_expected_revision: z.int().nonnegative().parse(expectedRevision),
  })
  return z.int().nonnegative().parse(data)
}

export async function uploadExamSubmission(
  ctx: WorkspaceContext,
  run: string,
  file: File,
  clientId: string,
): Promise<string> {
  const uploaded = await uploadDocument(
    ctx.client,
    ctx.session,
    ctx.config,
    resolveExamSubmissionTarget(run),
    file,
    clientId,
    ctx.signal,
  )
  return uploaded.current_version_id
}

export async function submitCourseExam(
  ctx: WorkspaceContext,
  run: string,
  versionId: string,
): Promise<string> {
  const data = await courseRpc(ctx, 'submit_course_exam', {
    p_run_id: uuid.parse(run),
    p_version_id: uuid.parse(versionId),
  })
  return z.string().min(1).parse(data)
}

export async function saveExamGrades(
  ctx: WorkspaceContext,
  run: string,
  scores: Record<string, number>,
  version: number,
  publish: boolean,
): Promise<void> {
  const validated = z.record(uuid, examScore).parse(scores)
  const data = await courseRpc(ctx, 'save_course_exam_grades', {
    p_run_id: uuid.parse(run),
    p_scores: validated,
    p_version: z.int().nonnegative().parse(version),
    p_publish: publish,
  })
  if (data !== true) throw new Error('unconfirmed')
}

export async function importExamGrades(
  ctx: WorkspaceContext,
  run: string,
  version: number,
  rows: readonly ExamGradeImportRow[],
): Promise<number> {
  const args = examGradeImportRequestSchema.parse({
    p_run_id: run,
    p_version: version,
    p_rows: rows,
  })
  const data = await courseRpc(ctx, 'import_course_exam_grades', args)
  return examGradeImportCountSchema.parse(data)
}

export async function readTextExamState(
  ctx: WorkspaceContext,
  run: string,
  options: { revision?: number | null; learnerId?: string | null; offset?: number } = {},
): Promise<TextExamState> {
  const data = await courseRpc(ctx, 'course_text_exam', {
    p_run_id: uuid.parse(run),
    p_revision: options.revision ?? null,
    p_learner_id: options.learnerId ? uuid.parse(options.learnerId) : null,
    p_offset: options.offset ?? 0,
  })
  return textExamStateSchema.parse(data)
}

export async function runTextExamAction(
  ctx: WorkspaceContext,
  run: string,
  action: TextExamActionPayload,
): Promise<number> {
  const args = textExamCommandSchema.parse({ p_run_id: run, ...action })
  const data = await courseRpc(ctx, 'course_text_exam_action', args)
  return z.int().parse(data)
}

export async function exportTextExamGrades(
  ctx: WorkspaceContext,
  run: string,
  paperRevision: number,
): Promise<number> {
  const headers = [
    'learner_id',
    'learner',
    'exam_revision',
    'grade_revision',
    'submitted_at',
    'score',
    'max_points',
    'passed',
    'released_at',
  ]
  const rows: unknown[][] = []
  let after: string | null = null
  let asOf: string | null = null
  do {
    const data = await courseRpc(ctx, 'course_text_exam_grade_export', {
      p_run_id: uuid.parse(run),
      p_revision: revision.parse(paperRevision),
      p_after: after,
      p_as_of: asOf,
    })
    const page = textExamExportPageSchema.parse(data)
    if ((after && page.next && page.next <= after) || (asOf && asOf !== page.as_of)) {
      throw new Error('export_cursor_changed')
    }
    for (const row of page.rows) {
      rows.push([
        row.learner_id,
        row.name ?? '',
        paperRevision,
        row.grade_revision,
        row.submitted_at,
        row.score,
        row.max_points,
        row.passed,
        row.released_at,
      ])
    }
    after = page.next
    asOf = page.as_of
  } while (after)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  downloadCsv(`text-exam-grades-v${paperRevision}.csv`, headers, rows)
  return rows.length
}
