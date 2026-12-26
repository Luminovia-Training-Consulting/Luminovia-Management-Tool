import { z } from 'zod'
import type { JsonValue } from '../../shared/generated/rust'
import type { TemplateContext } from './template-library'
import type { CourseWorkspace } from './course-workspace'
import { courseRpc } from './course-request'
import { instant } from './agenda-command'
import { validateSafeVideoUrl } from './lms-advanced'
const identifier = z.guid()
const instantValue = z.iso.datetime({ offset: true })
const base = {
  id: identifier,
  title: z
    .string()
    .min(1)
    .max(150)
    .refine((value) => !!value.trim()),
  archived: z.boolean().optional(),
}
const block = z.strictObject({
  id: identifier,
  kind: z.enum(['note', 'practice', 'checklist']),
  title: z.string().max(120),
  text: z.string().max(4000),
  answer: z.string().max(4000).optional(),
})
const advancedBlock = z
  .strictObject({
    id: identifier,
    kind: z.enum(['video', 'callout']),
    title: z.string().max(120),
    text: z.string().max(4000),
    url: z.string().max(2048).optional(),
    duration_seconds: z.int().min(0).max(86400).nullable().optional(),
  })
  .refine(
    (entry) => {
      if (entry.kind !== 'video') {
        return entry.url === undefined && entry.duration_seconds === undefined
      }
      const trimmed = entry.url?.trim() ?? ''
      return !trimmed || validateSafeVideoUrl(trimmed) !== null
    },
    { message: 'invalid_advanced_block' },
  )
const dripDate = z.union([z.string().regex(/^\d{4}-\d{2}-\d{2}$/), instantValue])
const dripRule = z.strictObject({
  unlock_at: dripDate.nullable().optional(),
  days_after_enrolment: z.int().min(0).max(3650).nullable().optional(),
  prerequisite_lesson_id: identifier.nullable().optional(),
})
const rich = z.strictObject({ type: z.literal('doc'), content: z.array(z.unknown()) })
const lesson = z.strictObject({
  ...base,
  objectives: z.string().max(1000),
  duration_minutes: z.int().min(0).max(1440),
  body: rich,
  material_ids: identifier.array().max(12).optional(),
  blocks: block.array().max(12).optional(),
  advanced_blocks: advancedBlock.array().max(12).optional(),
  drip: dripRule.optional(),
})
const moduleSchema = z.strictObject({
  ...base,
  description: z.string().max(1000),
  lessons: lesson.array().max(100),
})
export const curriculum = z.strictObject({ modules: moduleSchema.array().max(40) }).refine((value) => {
  const keys = value.modules
    .flatMap((module) => [module.id, ...module.lessons.map((row) => row.id)])
    .map((id) => id.toLowerCase())
  if (keys.length !== new Set(keys).size) return false
  for (const mod of value.modules) {
    for (const row of mod.lessons) {
      if (row.advanced_blocks?.length) {
        const blockIds = row.advanced_blocks.map((item) => item.id.toLowerCase())
        if (blockIds.length !== new Set(blockIds).size) return false
      }
    }
  }
  return new TextEncoder().encode(JSON.stringify(value)).length <= 500000
})
export type Curriculum = z.infer<typeof curriculum>
export type Lesson = Curriculum['modules'][number]['lessons'][number]
const version = z.int().nonnegative()
const studio = z.object({
  can_edit: z.boolean(),
  published_version: version,
  published_content: curriculum,
  published_at: instantValue.nullable(),
  draft_version: version,
  draft_base_version: version,
  draft_content: curriculum.nullable(),
  review: z
    .object({
      state: z.enum(['requested', 'approved', 'returned', 'scheduled', 'blocked']),
      publish_at: instantValue.nullable(),
    })
    .nullish(),
  versions: z.array(
    z.object({
      version: z.int().positive(),
      published_at: instantValue,
      module_count: z.int().nonnegative(),
    }),
  ),
})
export type Studio = z.infer<typeof studio>
export const reviewLabels = {
  requested: 'In Prüfung',
  approved: 'Freigegeben',
  returned: 'Zurückgegeben',
  scheduled: 'Geplant',
  blocked: 'Blockiert',
}
export const actions = {
  save_draft: 'Entwurf speichern',
  restore: 'Als Entwurf wiederherstellen',
  request_review: 'Prüfung anfragen',
  approve_review: 'Freigeben',
  return_review: 'Zurückgeben',
  cancel_review: 'Prüfung aufheben',
  publish: 'Jetzt veröffentlichen',
  schedule_publish: 'Veröffentlichung planen',
}
export type StudioChange =
  | { kind: 'save_draft'; content: Curriculum }
  | { kind: 'restore'; source: number }
  | { kind: 'schedule_publish'; date: string }
  | { kind: 'request_review' | 'approve_review' | 'return_review' | 'cancel_review' | 'publish' }
export function mayEdit(room: CourseWorkspace, data: Studio, kind: StudioChange['kind']) {
  if (
    !room.access.staff ||
    !room.writable ||
    !data.can_edit ||
    (!room.lms && !room.academy) ||
    data.draft_base_version !== data.published_version
  )
    return false
  const state = data.review?.state
  const manager = room.access.manager
  if (kind === 'save_draft' || kind === 'restore')
    return !state || state === 'returned' || state === 'blocked'
  if (!data.draft_content || data.draft_version === 0) return false
  switch (kind) {
    case 'publish':
      return !state || state === 'approved'
    case 'request_review':
      return !state || state === 'returned' || state === 'blocked'
    case 'approve_review':
    case 'return_review':
      return manager && state === 'requested'
    case 'cancel_review':
      return !!state && (manager || !['approved', 'scheduled'].includes(state))
    case 'schedule_publish':
      return manager && state === 'approved'
  }
}
export async function readStudio(ctx: TemplateContext, room: CourseWorkspace) {
  if (!(room.access.learner || room.access.staff) || (!room.academy && !room.lms)) throw new Error('denied')
  const data = studio.parse(await courseRpc(ctx, 'course_content_studio', { p_run_id: room.id }))
  if (!room.access.staff && (data.can_edit || data.draft_content || data.review || data.versions.length))
    throw new Error('denied')
  return data
}
export function scheduledInstant(input: string, zone?: string) {
  const iso = instant(input, zone)
  const diff = Date.parse(iso) - Date.now()
  if (diff <= 0 || diff > 365 * 86400000) throw new Error('time')
  return iso
}
export async function changeStudio(
  ctx: TemplateContext,
  room: CourseWorkspace,
  data: Studio,
  change: StudioChange,
  zone?: string,
) {
  if (!mayEdit(room, data, change.kind)) throw new Error('denied')
  const payload: { [key: string]: JsonValue } = {
    published_version: data.published_version,
    draft_version: data.draft_version,
  }
  if (change.kind === 'save_draft')
    payload.content = JSON.parse(JSON.stringify(curriculum.parse(change.content))) as JsonValue
  if (change.kind === 'restore') {
    if (!data.versions.some((item) => item.version === change.source)) throw new Error('denied')
    payload.source_version = change.source
  }
  if (change.kind === 'schedule_publish') payload.publish_at = scheduledInstant(change.date, zone)
  const saved = studio.parse(
    await courseRpc(ctx, 'course_content_action', {
      p_run_id: room.id,
      p_action: change.kind,
      p_payload: payload,
    }),
  )
  const publishing = change.kind === 'publish'
  const drafting = change.kind === 'save_draft' || change.kind === 'restore'
  const expected = {
    request_review: 'requested',
    approve_review: 'approved',
    return_review: 'returned',
    cancel_review: undefined,
    schedule_publish: 'scheduled',
    publish: undefined,
    save_draft: undefined,
    restore: undefined,
  }[change.kind]
  if (
    saved.published_version !== data.published_version + (publishing ? 1 : 0) ||
    saved.draft_version !== (publishing ? 0 : data.draft_version + (drafting ? 1 : 0)) ||
    saved.review?.state !== expected
  )
    throw new Error('unconfirmed')
}
// Render text and structural breaks only. Never feed authored HTML, attributes or embed URLs to Vue.
export function lessonText(body: Lesson['body']) {
  let count = 0
  function text(raw: unknown, depth: number): string {
    if (!raw || typeof raw !== 'object' || depth > 16 || ++count > 20000) return ''
    const node = raw as Record<string, unknown>
    if (node.type === 'text') return typeof node.text === 'string' ? node.text : ''
    if (node.type === 'hardBreak') return '\n'
    const content = Array.isArray(node.content)
      ? node.content.map((child) => text(child, depth + 1)).join('')
      : ''
    return ['paragraph', 'heading', 'listItem', 'codeBlock'].includes(String(node.type))
      ? content + '\n'
      : content
  }
  return text(body, 0).replace(/\n$/, '')
}
const simple = z.strictObject({
  type: z.literal('paragraph'),
  content: z
    .array(z.strictObject({ type: z.literal('text'), text: z.string() }))
    .max(1)
    .optional(),
})
export function plainLesson(body: Lesson['body']) {
  return simple.array().safeParse(body.content).success
}
export function paragraphs(input: string): Lesson['body'] {
  return {
    type: 'doc',
    content: input
      .split('\n')
      .map((text) =>
        text ? { type: 'paragraph', content: [{ type: 'text', text }] } : { type: 'paragraph' },
      ),
  }
}
