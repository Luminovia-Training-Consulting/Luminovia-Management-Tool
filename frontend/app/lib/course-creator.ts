import { z } from 'zod'
import { validZone } from '../../shared/courses/dates'
import { draftPayload, draftOptions, type Options } from './academy-courses'
import type { Installation } from './installation'
import { courseRpc } from './course-request'
import { mayPlan, planCompanies, templatePayload, type PlannerContext } from './course-planning'
import { readTemplates, templateLimit, templateName } from './template-library'
import { companyLimit } from './company-directory'

const id = z.uuid(),
  text = z.string()
const preset = z.object({
  id,
  revision: z.int().positive(),
  apply_delivery: z.boolean(),
  organisation_id: id,
  starts_at: text.nullable(),
  ends_at: text.nullable(),
})
export const snapshot = z.object({
  run: z.object({
    template_id: text,
    organisation_id: text,
    time_zone: text.refine(validZone),
    delivery_type: z.enum(['online', 'onsite']),
    venue: text,
    teaching_language: z.enum(['', 'de', 'en']).optional(),
    exam_required: z.boolean().optional(),
    operational_preset: preset.nullish(),
    archived: z.boolean(),
    sessions: z
      .array(z.object({ starts_at: text, ends_at: text, source_session_id: text.optional() }))
      .min(1)
      .max(60),
  }),
  content: z.object({
    title: text.max(200),
    description: text,
    syllabus: text,
    prerequisites: text,
    topic_ids: z.array(text),
    archived: z.boolean(),
  }),
})
const receipt = z.object({
  id,
  title: text,
  revision: z.int().positive(),
  updated_at: z.iso.datetime({ offset: true }),
  state: z.enum(['editing', 'created', 'discarded']),
  from_enquiry: z.boolean().optional(),
  course_run_id: id.nullable(),
  next_action: z.enum(['course', 'offer']).nullable(),
  payload: snapshot.nullable(),
})
export type CreatorSnapshot = z.infer<typeof snapshot>
export type Draft = z.infer<typeof receipt>
export type CreatorContext = PlannerContext & { flags: Installation }
function access(ctx: CreatorContext) {
  if (!ctx.flags.writable || (!ctx.flags.academy && !mayPlan(ctx.permissions))) throw new Error('denied')
}
export function freshSnapshot(): CreatorSnapshot {
  return {
    run: {
      template_id: '',
      organisation_id: '',
      time_zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      delivery_type: 'online',
      venue: '',
      teaching_language: '',
      archived: false,
      sessions: [{ starts_at: '', ends_at: '' }],
    },
    content: { title: '', description: '', syllabus: '', prerequisites: '', topic_ids: [], archived: false },
  }
}
export async function drafts(ctx: CreatorContext, key?: string) {
  access(ctx)
  const rows = z
    .array(receipt)
    .parse(await courseRpc(ctx, 'course_creator_drafts', { p_draft_id: key ? id.parse(key) : null }))
  if (key && (rows.length > 1 || rows.some((item) => item.id !== key))) throw new Error('denied')
  return rows
}
export type CreatorOptions = Options & { companyCursor?: string; templateCursor?: string }
export async function choices(
  ctx: CreatorContext,
  org = '',
  title = '',
  prior?: CreatorOptions,
): Promise<CreatorOptions> {
  access(ctx)
  if (ctx.flags.academy) {
    const data = await draftOptions(ctx, ctx.flags, org, title)
    if (!data) throw new Error('denied')
    return data
  }
  const [companies, templates] = await Promise.all([
    prior && !prior.companyCursor ? [] : planCompanies(ctx, prior?.companyCursor),
    prior && !prior.templateCursor ? [] : readTemplates(ctx, prior?.templateCursor),
  ])
  return {
    companyCursor: companies.length === companyLimit ? companies.at(-1)?.id : undefined,
    templateCursor: templates.length === templateLimit ? templates.at(-1)?.id : undefined,
    organisations: [
      ...(prior?.organisations ?? []),
      ...companies.filter((item) => !item.archived_at).map(({ id, name }) => ({ id, name })),
    ],
    templates: [
      ...(prior?.templates ?? []),
      ...templates
        .filter((item) => !item.archived_at)
        .map((item) => ({
          id: item.id,
          title: templateName(item),
          owner_organisation_id: item.owner_organisation_id,
        })),
    ],
  }
}
export function confirmation(input: CreatorSnapshot, options: Options, academy: boolean, source?: Draft) {
  const { run, content } = snapshot.parse(input)
  const org = run.organisation_id
  if (
    (source?.from_enquiry && org !== source.payload?.run.organisation_id) ||
    (academy && !org) ||
    (org && !options.organisations.some((o) => o.id === org))
  )
    throw new Error('organisation')
  const template = options.templates.find((t) => t.id === run.template_id)
  if (
    run.template_id &&
    (!template || (template.owner_organisation_id && template.owner_organisation_id !== org))
  )
    throw new Error('template')
  const schedule = draftPayload({
    zone: run.time_zone,
    venue: run.venue,
    delivery: run.delivery_type,
    slots: run.sessions.map((item) => ({ start: item.starts_at, end: item.ends_at })),
  })
  const defaults = run.operational_preset
  if (defaults && (defaults.organisation_id !== org || academy)) throw new Error('preset')
  const fields = template
    ? null
    : templatePayload({ ...content, exam_required: !!run.exam_required }).p_payload
  return {
    run: {
      ...schedule,
      organisation_id: org,
      template_id: run.template_id,
      teaching_language: run.teaching_language ?? '',
      ...(run.exam_required === undefined ? {} : { exam_required: run.exam_required }),
      ...(defaults
        ? {
            operational_preset: {
              id: defaults.id,
              revision: defaults.revision,
              apply_delivery: defaults.apply_delivery,
            },
          }
        : {}),
    },
    content: fields
      ? {
          title: fields.title,
          description: fields.description,
          syllabus: fields.syllabus,
          prerequisites: fields.prerequisites,
          topic_ids: fields.topic_ids,
        }
      : null,
    next_action: 'course',
  }
}
async function command(
  ctx: CreatorContext,
  key: string,
  revision: number,
  action: 'save' | 'create_course' | 'discard' | 'duplicate',
  payload: Record<string, unknown>,
) {
  access(ctx)
  const row = receipt.parse(
    await courseRpc(ctx, 'course_creator_draft_action', {
      p_action: action,
      p_draft_id: id.parse(key),
      p_expected_revision: revision,
      p_payload: payload,
    }),
  )
  const target = action === 'duplicate' ? payload.new_id : key
  const state = action === 'create_course' ? 'created' : action === 'discard' ? 'discarded' : 'editing'
  if (row.id !== target || row.state !== state || (state === 'created' && !row.course_run_id))
    throw new Error('unconfirmed')
  return row
}
export async function manageDraft(ctx: CreatorContext, row: Draft, copy?: string) {
  if (row.state !== 'editing' || (copy && row.from_enquiry)) throw new Error('denied')
  return command(
    ctx,
    row.id,
    row.revision,
    copy ? 'duplicate' : 'discard',
    copy ? { new_id: id.parse(copy) } : {},
  )
}
/** Only the last confirmed revision advances. Replay a lost save before sending subsequent input. */
export function draftWriter(ctx: CreatorContext, key: string, initial?: Draft) {
  if (initial && (initial.id !== key || initial.state !== 'editing' || !initial.payload))
    throw new Error('denied')
  let revision = initial?.revision ?? 0
  let saved = initial?.payload ? JSON.stringify(initial.payload) : ''
  let pending = ''
  let closed = false
  let tail = Promise.resolve()
  async function save(serialized: string) {
    pending = serialized
    const result = await command(ctx, key, revision, 'save', JSON.parse(serialized))
    if (result.revision < revision || result.revision > revision + 1) throw new Error('unconfirmed')
    saved = serialized
    pending = ''
    revision = result.revision
  }
  return (input: CreatorSnapshot, options?: Options) => {
    const data = snapshot.parse(input)
    const serialized = JSON.stringify(data)
    const run = options ? confirmation(data, options, ctx.flags.academy, initial) : undefined
    const task = tail.then(async () => {
      if (
        closed ||
        (initial?.from_enquiry && data.run.organisation_id !== initial.payload?.run.organisation_id)
      )
        throw new Error('denied')
      if (pending) await save(pending)
      if (saved !== serialized) await save(serialized)
      if (run) {
        const result = await command(ctx, key, revision, 'create_course', run)
        closed = true
        return result.course_run_id
      }
    })
    tail = task.then(
      () => {},
      () => {},
    )
    return task
  }
}
