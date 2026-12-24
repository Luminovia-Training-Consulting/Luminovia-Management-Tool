import { z } from 'zod'
import type { JsonValue } from '../../shared/generated/rust'
import {
  assignmentDefinition,
  assignmentActionResult,
  assignmentReviewImport,
  courseAssignmentsProjection,
  rubricIsOrdered,
  blankCriterion,
  assignmentTeamInput,
  type CourseAssignment,
  type CourseAssignmentAttempt,
  type CourseAssignmentsProjection,
} from '../../shared/courses/course-assignment-schema'
import { zonedInstantForScheduleEdit } from '../../shared/courses/dates'
import { parseIsoOffsetEpochMs, validZone } from '../../shared/courses/instants'
import { courseRpc } from './course-request'
import { uploadDocument } from './document-upload'
import { getDateTimeFormatter } from './format-cache'
import type { TemplateContext } from './template-library'
import type { CourseWorkspace, WorkspaceContext } from './course-workspace'

export type Task = CourseAssignment
export type Attempt = CourseAssignmentAttempt
export type Projection = CourseAssignmentsProjection
export type ReviewImportRow = z.infer<typeof assignmentReviewImport>['rows'][number]

export const criterion = blankCriterion

export function localDatetimeInput(instant: string, zone: string): string {
  const ms =
    parseIsoOffsetEpochMs(instant) ??
    (/[zZ]|[+-]\d{2}:\d{2}$/.test(instant) ? Number.NaN : Date.parse(instant))
  if (!Number.isFinite(ms) || !validZone(zone)) return ''
  const parts = getDateTimeFormatter('en-US', {
    timeZone: zone,
    hourCycle: 'h23',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  }).formatToParts(ms)
  let year = ''
  let month = ''
  let day = ''
  let hour = ''
  let minute = ''
  for (const part of parts) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
    else if (part.type === 'hour') hour = part.value
    else if (part.type === 'minute') minute = part.value
  }
  return `${year}-${month}-${day}T${hour === '24' ? '00' : hour}:${minute}`
}

export function taskFields(zone: string, task?: Task) {
  return {
    title: task?.title ?? '',
    instructions: task?.instructions ?? '',
    due_at: task ? localDatetimeInput(task.due_at, zone) : '',
    max_attempts: String(task?.max_attempts ?? 1),
    rubric: task ? structuredClone(task.rubric) : [criterion()],
  }
}

export function taskPayload(fields: ReturnType<typeof taskFields>, zone: string, task?: Task) {
  const due_at = zonedInstantForScheduleEdit(fields.due_at, zone, task?.due_at, zone)
  const result = assignmentDefinition.parse({
    ...fields,
    due_at,
    max_attempts: Number(fields.max_attempts),
  })
  if (!rubricIsOrdered(result.rubric)) throw new Error('rubric')
  return result
}

export function reviewFields(attempt: Attempt) {
  return {
    feedback: attempt.review?.feedback ?? '',
    private_note: attempt.review?.private_note ?? '',
    scores: attempt.rubric.map((_, i) => String(attempt.review?.scores[i] ?? 0)),
    state: attempt.review?.state ?? 'draft',
  }
}

export function isRevisionConflict(error: unknown) {
  if (!error || typeof error !== 'object') return false
  const code = 'code' in error ? error.code : undefined
  const message = 'message' in error ? error.message : undefined
  return code === 'PT409' || code === '40001' || message === 'revision_conflict'
}

export async function readAssignments(
  ctx: TemplateContext,
  room: CourseWorkspace,
  key: string,
  offset: number,
) {
  if (!room.lms || !(room.access.staff || room.access.learner || (!room.academy && room.access.client)))
    throw new Error('denied')
  const normalized = key ? z.uuid().parse(key).toLowerCase() : ''
  const data = courseAssignmentsProjection.parse(
    await courseRpc(ctx, 'course_assignments', {
      p_run_id: room.id,
      p_assignment_id: normalized || null,
      p_offset: z.int().nonnegative().parse(offset),
    }),
  )
  if (
    (data.detail?.assignment_id ?? '').toLowerCase() !== normalized ||
    new Set(data.assignments.map((task) => task.id)).size !== data.assignments.length
  )
    throw new Error('scope')
  return data
}

type Management =
  | { action: 'save'; id: string; payload: ReturnType<typeof taskPayload> }
  | { action: 'publish' }
  | { action: 'extend'; user: string; date: string }
  | { action: 'save_team'; payload: z.infer<typeof assignmentTeamInput> }
  | { action: 'remove_team'; id: string }

export type Change =
  | Management
  | { action: 'review'; attempt: string; fields: ReturnType<typeof reviewFields> }
  | { action: 'import_reviews'; rows: ReviewImportRow[] }
  | { action: 'submit'; version: string }

function sameIdSet(left: string[], right: string[]) {
  if (left.length !== right.length) return false
  const a = [...left].sort()
  const b = [...right].sort()
  return a.every((value, index) => value === b[index])
}

function validImportRows(task: Task, actor: string, rows: ReviewImportRow[]) {
  const payload = assignmentReviewImport.parse({ rows })
  const seen = new Set<string>()
  for (const row of payload.rows) {
    if (seen.has(row.attempt_id)) throw new Error('import')
    seen.add(row.attempt_id)
    const attempt = task.attempts.find((entry) => entry.id === row.attempt_id)
    if (
      !attempt ||
      actor === attempt.user_id ||
      attempt.import_eligible !== true ||
      !attempt.rubric_version ||
      attempt.rubric_version !== row.rubric_version ||
      (attempt.review?.version ?? 0) !== row.review_version ||
      (attempt.review !== null && attempt.review.state !== 'draft') ||
      row.scores.length !== attempt.rubric.length ||
      attempt.rubric.some((item, index) => !item.levels.some((level) => level.points === row.scores[index]))
    )
      throw new Error('import')
    if (row.review_version > 0 && attempt.review?.scores.every((score, index) => score === row.scores[index]))
      throw new Error('import')
  }
  return payload
}

export function assignmentRequest(room: CourseWorkspace, view: Projection, actor: string, change: Change) {
  if (!room.writable || !room.lms || (!view.can_manage && change.action !== 'submit'))
    throw new Error('denied')
  const task = view.detail
  const fields = (
    p_payload: JsonValue,
    p_expected_version: number,
    p_assignment_id = task?.assignment_id,
  ) => ({
    p_run_id: room.id,
    p_assignment_id: z.uuid().parse(p_assignment_id),
    p_action: change.action,
    p_payload,
    p_expected_version,
  })
  if (change.action === 'save') {
    if ((task && task.assignment_id !== change.id) || !rubricIsOrdered(change.payload.rubric))
      throw new Error('scope')
    return fields(assignmentDefinition.parse(change.payload), task?.version ?? 0, change.id)
  }
  if (!task) throw new Error('scope')
  if (change.action === 'publish') return fields({}, task.version)
  if (change.action === 'submit') {
    if (!room.access.learner || !task.can_submit || task.version !== task.published_version)
      throw new Error('denied')
    return fields({ file_version_id: z.uuid().parse(change.version) }, task.version)
  }
  if (change.action === 'extend') {
    if (
      actor === change.user ||
      !task.published_version ||
      !room.roster?.some((row) => row.user_id === change.user && row.status === 'enrolled')
    )
      throw new Error('denied')
    const extension = task.extensions.find((e) => e.user_id === change.user)
    const due_at = z.iso.datetime({ offset: true }).parse(change.date)
    if (Date.parse(due_at) <= Math.max(Date.now(), Date.parse(extension?.due_at ?? task.due_at)))
      throw new Error('deadline')
    return fields({ user_id: change.user, due_at }, extension?.version ?? 0)
  }
  if (!room.access.staff) throw new Error('denied')
  if (change.action === 'save_team' || change.action === 'remove_team') {
    const id = change.action === 'save_team' ? change.payload.team_id : change.id
    const team = task.teams.find((row) => row.id === id)
    if (change.action === 'remove_team') {
      if (!team) throw new Error('denied')
      if (team.locked) throw new Error('locked')
      return fields({ team_id: id }, team.version)
    }
    const payload = assignmentTeamInput.parse(change.payload)
    if (new Set(payload.member_ids).size !== payload.member_ids.length) throw new Error('team')
    const unchangedMembers = team !== undefined && sameIdSet(payload.member_ids, team.member_ids)
    if (team?.locked && !unchangedMembers) throw new Error('locked')
    if (
      (!unchangedMembers &&
        payload.member_ids.some(
          (memberId) => !room.roster?.some((row) => row.user_id === memberId && row.status === 'enrolled'),
        )) ||
      (payload.rubric && !rubricIsOrdered(payload.rubric))
    )
      throw new Error('team')
    return fields(payload, team?.version ?? 0)
  }
  if (change.action === 'import_reviews') {
    return fields(validImportRows(task, actor, change.rows), 0)
  }
  const attempt = task.attempts.find((row) => row.id === change.attempt)
  if (!attempt || actor === attempt.user_id) throw new Error('denied')
  const { feedback, private_note, state } = change.fields
  const scores = change.fields.scores.map(Number)
  if (
    (state === 'revision_requested' && !feedback.trim()) ||
    scores.length !== attempt.rubric.length ||
    attempt.rubric.some((item, index) => !item.levels.some((level) => level.points === scores[index]))
  )
    throw new Error('review')
  return fields(
    { attempt_id: attempt.id, scores, feedback, private_note, state },
    attempt.review?.version ?? 0,
  )
}

export async function writeAssignment(
  ctx: TemplateContext,
  room: CourseWorkspace,
  view: Projection,
  change: Change,
) {
  const request = assignmentRequest(room, view, ctx.session.user.id, change)
  const receipt = assignmentActionResult.parse(await courseRpc(ctx, 'course_assignment_action', request))
  if (
    ['save', 'publish', 'extend', 'import_reviews'].includes(request.p_action) &&
    receipt.id !== request.p_assignment_id
  )
    throw new Error('receipt')
  if (request.p_action === 'import_reviews' && receipt.imported === undefined) throw new Error('receipt')
  return receipt.id
}

export async function importAssignmentReviews(
  ctx: TemplateContext,
  room: CourseWorkspace,
  view: Projection,
  rows: ReviewImportRow[],
) {
  const request = assignmentRequest(room, view, ctx.session.user.id, { action: 'import_reviews', rows })
  const receipt = assignmentActionResult.parse(await courseRpc(ctx, 'course_assignment_action', request))
  if (receipt.id !== request.p_assignment_id || receipt.imported === undefined) throw new Error('receipt')
  return { id: receipt.id, imported: receipt.imported }
}

export async function uploadAssignmentSubmission(
  ctx: WorkspaceContext,
  room: CourseWorkspace,
  assignmentId: string,
  file: File,
  clientId: string,
) {
  if (ctx.run !== room.id || !room.writable || !room.lms || !room.access.learner) throw new Error('denied')
  const uploaded = await uploadDocument(
    ctx.client,
    ctx.session,
    ctx.config,
    {
      scope: 'assignment-submission',
      kind: 'participant_submission',
      runId: room.id,
      assignmentId: z.uuid().parse(assignmentId),
    },
    file,
    clientId,
    ctx.signal,
  )
  return uploaded.current_version_id
}

export function eligibleImportAttempts(task: Task, actor: string) {
  return task.attempts.filter(
    (attempt) =>
      attempt.import_eligible === true &&
      attempt.user_id !== actor &&
      Boolean(attempt.rubric_version) &&
      (attempt.review === null || attempt.review.state === 'draft'),
  )
}

function parseCsvLines(text: string): string[][] {
  const cleaned = text.replace(/^\uFEFF/, '').trim()
  if (!cleaned) return []
  const firstLine = cleaned.split(/\r?\n/, 1)[0] ?? ''
  const delimiter = firstLine.split(';').length > firstLine.split(',').length ? ';' : ','
  const rows: string[][] = []
  let row: string[] = []
  let cell = ''
  let quoted = false
  for (let i = 0; i < cleaned.length; i++) {
    const ch = cleaned[i]!
    const next = cleaned[i + 1]
    if (quoted) {
      if (ch === '"' && next === '"') {
        cell += '"'
        i++
      } else if (ch === '"') {
        quoted = false
      } else {
        cell += ch
      }
    } else if (ch === '"' && cell.length === 0) {
      quoted = true
    } else if (ch === delimiter) {
      row.push(cell.trim())
      cell = ''
    } else if (ch === '\n' || (ch === '\r' && next === '\n')) {
      if (ch === '\r') i++
      row.push(cell.trim())
      if (row.some(Boolean)) rows.push(row)
      row = []
      cell = ''
    } else if (ch === '\r') {
      row.push(cell.trim())
      if (row.some(Boolean)) rows.push(row)
      row = []
      cell = ''
    } else {
      cell += ch
    }
  }
  if (quoted) throw new Error('import')
  row.push(cell.trim())
  if (row.some(Boolean)) rows.push(row)
  return rows
}

export function reviewImportCsvTemplate(runId: string, task: Task, actor: string) {
  const eligible = eligibleImportAttempts(task, actor)
  const width = Math.max(1, ...eligible.map((item) => item.rubric.length))
  const headers = [
    'course_id',
    'assignment_id',
    'attempt_id',
    'name',
    'rubric_version',
    'review_version',
    ...Array.from({ length: width }, (_, index) => `criterion_${index + 1}`),
  ]
  const escape = (value: string | number) => {
    const text = String(value)
    return /[",;\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text
  }
  const lines = eligible.map((attempt) =>
    [
      runId,
      task.assignment_id,
      attempt.id,
      attempt.team_title ?? attempt.display_name,
      attempt.rubric_version ?? '',
      attempt.review?.version ?? 0,
      ...Array.from({ length: width }, (_, index) => attempt.review?.scores[index] ?? ''),
    ]
      .map(escape)
      .join(','),
  )
  return [headers.join(','), ...lines].join('\n')
}

export function parseReviewImport(raw: string, runId: string, task: Task, actor: string): ReviewImportRow[] {
  const trimmed = raw.replace(/^\uFEFF/, '').trim()
  if (!trimmed) throw new Error('import')
  if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
    const parsed: unknown = JSON.parse(trimmed)
    const candidate = Array.isArray(parsed) ? { rows: parsed } : parsed
    return validImportRows(task, actor, assignmentReviewImport.parse(candidate).rows).rows
  }
  const lines = parseCsvLines(trimmed)
  if (lines.length < 2) throw new Error('import')
  const header = lines[0]!.map((col) => col.toLowerCase())
  const full =
    header[0] === 'course_id' &&
    header[1] === 'assignment_id' &&
    header[2] === 'attempt_id' &&
    header[4] === 'rubric_version' &&
    header[5] === 'review_version'
  const compact =
    header[0] === 'attempt_id' && header[1] === 'rubric_version' && header[2] === 'review_version'
  if (!full && !compact) throw new Error('import')
  const scoreStart = full ? 6 : 3
  const rows: ReviewImportRow[] = []
  const scorePattern = /^(0|[1-9][0-9]{0,2}|1000)$/
  for (const cols of lines.slice(1)) {
    if (full && (cols[0] !== runId || cols[1] !== task.assignment_id)) throw new Error('import')
    const attemptId = cols[full ? 2 : 0] ?? ''
    const rubricVersionRaw = cols[full ? 4 : 1] ?? ''
    const reviewVersionRaw = cols[full ? 5 : 2] ?? ''
    const cells = cols.slice(scoreStart)
    if (!cells.some(Boolean)) continue
    const attempt = task.attempts.find((item) => item.id === attemptId)
    if (!attempt) throw new Error('import')
    const scoreCells = cells.slice(0, attempt.rubric.length)
    if (
      cells.slice(attempt.rubric.length).some(Boolean) ||
      scoreCells.length !== attempt.rubric.length ||
      scoreCells.some((cell) => !scorePattern.test(cell)) ||
      !/^[1-9][0-9]*$/.test(rubricVersionRaw) ||
      !/^(0|[1-9][0-9]*)$/.test(reviewVersionRaw)
    )
      throw new Error('import')
    const scores = scoreCells.map(Number)
    if (attempt.review?.version && attempt.review.scores.every((score, index) => score === scores[index]))
      continue
    rows.push({
      attempt_id: attemptId,
      rubric_version: Number(rubricVersionRaw),
      review_version: Number(reviewVersionRaw),
      scores,
    })
  }
  return validImportRows(task, actor, rows).rows
}
