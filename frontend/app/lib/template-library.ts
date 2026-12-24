import { z } from 'zod'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { instant, uuid as id } from '../../shared/wire/zod-primitives'
import { assertCurrent } from './portal-setup'
import { withReadRetry } from './read-retry'
import type { NativeRpcArgs, NativeRpcName } from './scoped-rpc'

type CourseLibraryRpc = Extract<NativeRpcName, 'course_library'>
type TemplateLookupArgs = Extract<NativeRpcArgs<CourseLibraryRpc>, { p_lookup: 'templates' }>
type LinkedLookupArgs = Extract<NativeRpcArgs<CourseLibraryRpc>, { p_lookup: 'linked' }>

export type TemplateContext = { client: SupabaseClient; session: Session; signal: AbortSignal }
export const templateLimit = 50
export const courseTemplateSchema = z.object({
  id,
  title: z.string().nullable(),
  description: z.string().nullable(),
  syllabus: z.string().nullable(),
  prerequisites: z.string().nullable(),
  exam_required: z.boolean(),
  archived_at: instant.nullable(),
  owner_organisation_id: id.nullable(),
  building_block_id: id.nullable(),
  building_block_source_id: id.nullable(),
  course_template_topics: z.array(z.object({ topic_id: id })),
})
export type CourseTemplate = z.infer<typeof courseTemplateSchema>
export const templateName = (item: CourseTemplate) => item.title?.trim() || 'Unbenannte Vorlage'

export function templatePage(data: unknown, after?: string) {
  const rows = z.array(courseTemplateSchema).max(templateLimit).parse(data)
  let previous = after
  for (const row of rows) {
    if (previous && row.id <= previous) throw new Error('invalid_template_cursor')
    previous = row.id
  }
  return rows
}

async function library(
  { client, session, signal }: TemplateContext,
  args: TemplateLookupArgs | LinkedLookupArgs,
) {
  return withReadRetry(
    async () => {
      await assertCurrent(client, session)
      signal.throwIfAborted()
      const { data, error } = await client
        .rpc('course_library' satisfies CourseLibraryRpc, args)
        .setHeader('Authorization', 'Bearer ' + session.access_token)
        .abortSignal(signal)
      signal.throwIfAborted()
      if (error) throw error
      return data
    },
    { signal },
  )
}

export async function readTemplates(context: TemplateContext, after?: string) {
  const data = await library(context, {
    p_lookup: 'templates',
    ...(after ? { after: id.parse(after) } : {}),
  })
  return templatePage(data, after)
}

// Only existence and a few navigable examples are needed. Rust checks all
// dependencies again when issuing and confirming the deletion plan.
export async function linkedRuns(context: TemplateContext, target: string) {
  const data = await library(context, { p_lookup: 'linked', template: id.parse(target) })
  return z.array(z.object({ id })).max(250).parse(data).slice(0, 5)
}
