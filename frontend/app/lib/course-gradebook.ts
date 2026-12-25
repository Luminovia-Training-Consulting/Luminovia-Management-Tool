/** Form validation and the role-scoped course gradebook response contract. */
import { z } from 'zod'

export const courseGradeBandSchema = z
  .object({
    minimum: z.number().int().min(0).max(100),
    label: z.string().trim().min(1).max(80),
  })
  .strict()

const bandPolicySchema = z
  .object({
    scheme: z.literal('bands'),
    bands: z.array(courseGradeBandSchema).min(2).max(10),
  })
  .strict()
  .superRefine(({ bands }, context) => {
    if (!bands.some(({ minimum }) => minimum === 0)) {
      context.addIssue({
        code: 'custom',
        path: ['bands'],
        message: 'A band beginning at zero is required',
      })
    }
    if (new Set(bands.map(({ minimum }) => minimum)).size !== bands.length) {
      context.addIssue({
        code: 'custom',
        path: ['bands'],
        message: 'Band thresholds must be unique',
      })
    }
    if (new Set(bands.map(({ label }) => label.toLocaleLowerCase())).size !== bands.length) {
      context.addIssue({
        code: 'custom',
        path: ['bands'],
        message: 'Band labels must be unique',
      })
    }
  })

export const courseGradePolicySchema = z.discriminatedUnion('scheme', [
  z.object({ scheme: z.literal('percentage'), bands: z.tuple([]) }).strict(),
  bandPolicySchema,
])

import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'
import type { CourseWorkspace } from './course-workspace'
import { csvText } from './finance-csv'
import { saveBlob } from './document-download'
const percent = z.int().min(0).max(100)
const timestamp = z.iso.datetime({ offset: true })
const result = z.object({ grade_percent: percent.nullable(), grade_label: z.string().nullable() })
const grade = result.extend({
  revision: z.int().positive(),
  attempt_id: z.uuid(),
  quiz_version: z.int().positive(),
  score: percent,
  passed: z.boolean(),
  policy_version: z.int().positive(),
  corrected: z.boolean(),
  published_at: timestamp,
  reason: z.string().nullish(),
})
const learner = z.object({
  user_id: z.uuid(),
  name: z.string(),
  status: z.enum(['enrolled', 'completed']),
  best_attempt: z
    .object({
      id: z.uuid(),
      quiz_version: z.int().positive(),
      score: percent,
      passed: z.boolean(),
      created_at: timestamp,
    })
    .nullable(),
  preview: result.nullable(),
  grade: grade.nullable(),
})
const page = z.object({
  can_manage: z.boolean(),
  policy: z
    .object({
      version: z.int().positive(),
      scheme: z.enum(['percentage', 'bands']),
      bands: z.array(courseGradeBandSchema),
      created_at: timestamp,
    })
    .nullable(),
  learners: z.array(learner).max(20),
  own_grade: grade.nullable(),
  total: z.int().nonnegative(),
  offset: z.int().nonnegative(),
  limit: z.literal(20),
})
export type GradeBook = z.infer<typeof page>
export type GradePolicy = z.infer<typeof courseGradePolicySchema>
export function markText(mark: z.infer<typeof result> | null) {
  return mark?.grade_label ?? (mark?.grade_percent != null ? mark.grade_percent + ' %' : 'Offen')
}
function guard(room: CourseWorkspace) {
  if (!room.lms || !(room.access.staff || room.access.learner)) throw new Error('denied')
}
export async function readGrades(ctx: TemplateContext, room: CourseWorkspace, offset: number) {
  guard(room)
  const book = page.parse(
    await courseRpc(ctx, 'course_gradebook', {
      p_run_id: room.id,
      p_limit: 20,
      p_offset: z.int().nonnegative().parse(offset),
    }),
  )
  if (
    book.offset !== offset ||
    new Set(book.learners.map((row) => row.user_id)).size !== book.learners.length ||
    (!room.access.staff && (book.learners.length || book.can_manage || book.policy || book.own_grade?.reason))
  )
    throw new Error('denied')
  if (book.policy) courseGradePolicySchema.parse({ scheme: book.policy.scheme, bands: book.policy.bands })
  return book
}
export async function readHistory(
  ctx: TemplateContext,
  room: CourseWorkspace,
  user: string | null,
  before: number | null,
) {
  guard(room)
  if (user && !room.access.staff) throw new Error('denied')
  const data = z
    .object({ revisions: z.array(grade).max(20), next_before: z.int().positive().nullable() })
    .parse(
      await courseRpc(ctx, 'course_gradebook_history', {
        p_run_id: room.id,
        p_user_id: user,
        p_before_revision: before,
        p_limit: 20,
      }),
    )
  if (
    data.revisions.some(
      (row, i) =>
        (!room.access.staff && row.reason) ||
        row.revision >= (data.revisions[i - 1]?.revision ?? before ?? Infinity),
    ) ||
    (data.next_before !== null && data.next_before !== data.revisions.at(-1)?.revision)
  )
    throw new Error('mismatch')
  return data
}
export async function exportGrades(ctx: TemplateContext, room: CourseWorkspace) {
  guard(room)
  if (!room.access.staff) throw new Error('denied')
  const rows = z
    .array(z.object({ user_id: z.uuid(), name: z.string(), grade }))
    .max(5000)
    .parse(await courseRpc(ctx, 'course_gradebook_export', { p_run_id: room.id }))
  ctx.signal.throwIfAborted()
  const csv = csvText([
    ['ID', 'Name', 'Bewertung', 'Ergebnis (%)', 'Bestanden', 'Version', 'Veröffentlicht'],
    ...rows.map((row) => [
      row.user_id,
      row.name,
      markText(row.grade),
      row.grade.score,
      row.grade.passed ? 'Ja' : 'Nein',
      row.grade.revision,
      row.grade.published_at,
    ]),
  ])
  saveBlob(new Blob([csv], { type: 'text/csv;charset=utf-8' }), 'bewertungen-' + room.id + '.csv')
}
export type GradeChange =
  | { kind: 'policy'; policy: GradePolicy }
  | { kind: 'publish'; user: string; reason: string }
  | { kind: 'correct'; user: string; reason: string; value: string }
export async function changeGrade(
  ctx: TemplateContext,
  room: CourseWorkspace,
  book: GradeBook,
  change: GradeChange,
) {
  guard(room)
  if (!room.access.staff || !book.can_manage || !room.writable) throw new Error('denied')
  const version = book.policy?.version ?? 0
  const save = (payload: { [key: string]: import('../../shared/generated/rust').JsonValue }) =>
    courseRpc(ctx, room.academy ? 'academy_learning_action' : 'course_workspace_action', {
      p_run_id: room.id,
      p_action: 'gradebook_' + change.kind,
      p_payload: payload,
      p_expected_version: version,
    })
  if (change.kind === 'policy')
    return z
      .object({ version: z.literal(version + 1) })
      .parse(await save(courseGradePolicySchema.parse(change.policy)))
  const learner = book.learners.find((row) => row.user_id === change.user)
  if (!learner || !book.policy) throw new Error('denied')
  const revision = learner.grade?.revision ?? 0
  const common = {
    user_id: change.user,
    expected_revision: revision,
    reason: z
      .string()
      .trim()
      .min(revision ? 3 : 0)
      .max(500)
      .parse(change.reason),
  }
  if (change.kind === 'publish') {
    if (!learner.best_attempt || !learner.preview) throw new Error('denied')
    return z
      .object({ revision: z.literal(revision + 1) })
      .parse(await save({ ...common, attempt_id: learner.best_attempt.id }))
  }
  if (
    !learner.grade ||
    (book.policy.scheme === 'percentage'
      ? !/^(?:100|[0-9]{1,2})$/.test(change.value)
      : !book.policy.bands.some((b) => b.label === change.value))
  )
    throw new Error('invalid')
  return z
    .object({ revision: z.literal(revision + 1) })
    .parse(await save({ ...common, grade_value: change.value }))
}

export * from './course-gradebook-weighted'
