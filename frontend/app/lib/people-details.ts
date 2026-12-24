import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { scopedReadRpc as readRpc, scopedRpc as rpc } from './scoped-rpc'
import { withReadRetry } from './read-retry'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { peopleAccess, readAccounts, type Person } from './people-directory'
import { readProfileFiles, qualificationTopics, type ProfileFile } from './profile'
import { reviewSchema, type Review } from './profile-evidence'
import { uploadDocument } from './document-upload'

export type PeopleContext = {
  client: SupabaseClient
  session: Session
  roles: readonly string[]
  permissions: readonly string[]
  signal: AbortSignal
}
const id = z.uuid()
const lecturer = z.object({ id, display_name: z.string() })
const label = z.object({ id, label_de: z.string().nullable(), label_en: z.string().nullable() })
const summary = z.object({
  id,
  display_name: z.string().nullish(),
  bio_de: z.string().nullish(),
  bio_en: z.string().nullish(),
  languages: z.array(z.string()),
  country: z.string(),
  teaching_experience: z.string(),
  teaching_minutes: z.number().int().nullable(),
  topics: z.array(label.extend({ verified: z.boolean() })),
  cv: z.object({ id, current_version_id: id, name: z.string() }).nullable(),
  certificates: z
    .array(z.object({ id, current_version_id: id, name: z.string(), status: z.string() }))
    .optional(),
})
const directory = z.object({ lecturers: z.array(lecturer).max(25), next: id.nullable() })
const feedback = z.object({
  lecturer: lecturer.extend({ teaching_minutes: z.number().int().nonnegative() }),
  qualifications: z.array(label),
  reviews: z
    .array(
      z.object({ id, rater_role: z.enum(['learner', 'company']), score: z.number().int().min(1).max(5) }),
    )
    .max(25),
  next: id.nullable(),
})
export type PersonDetails = z.infer<typeof summary>
export type CompanyLecturers = z.infer<typeof directory>
export type CompanyFeedback = z.infer<typeof feedback>

export async function personDetails(ctx: PeopleContext, user: string) {
  const result = summary.parse(await readRpc(ctx, 'person_profile', { p_user_id: id.parse(user) }))
  if (result.id !== user) throw new Error('person_mismatch')
  return result
}
function companyOnly(ctx: PeopleContext) {
  if (!ctx.roles.includes('client')) throw new Error('denied')
}
function cursor(items: { id: string }[], next: string | null, after: string | null) {
  const keys = new Set(items.map((item) => item.id))
  if (keys.size !== items.length || (after && keys.has(after)) || (next && !keys.has(next)))
    throw new Error('invalid_cursor')
}
export async function companyLecturers(ctx: PeopleContext, search: string, after: string | null) {
  companyOnly(ctx)
  const page = directory.parse(
    await readRpc(ctx, 'company_lecturer_feedback', {
      p_user_id: null,
      p_search: search.trim(),
      p_after: after,
    }),
  )
  // Rust selects by ID, then sorts the visible page by display name.
  cursor(page.lecturers, page.next, after)
  return page
}
export async function companyFeedback(ctx: PeopleContext, user: string, after: string | null) {
  companyOnly(ctx)
  const page = feedback.parse(
    await readRpc(ctx, 'company_lecturer_feedback', {
      p_user_id: id.parse(user),
      p_search: '',
      p_after: after,
    }),
  )
  if (page.lecturer.id !== user) throw new Error('person_mismatch')
  cursor(page.reviews, page.next, after)
  return page
}
export function evidenceAllowed(ctx: PeopleContext, row: Person) {
  return (
    peopleAccess(ctx.roles, ctx.permissions, undefined).evidence &&
    row.id !== ctx.session.user.id &&
    row.account?.active === true &&
    row.account.id === row.id &&
    row.account.roles.some((role) => ['lecturer', 'senior_lecturer', 'admin', 'owner'].includes(role))
  )
}
export function activationAllowed(ctx: PeopleContext, row: Person) {
  const account = row.account
  return (
    !!account &&
    row.id === account.id &&
    account.id !== ctx.session.user.id &&
    account.can_change_active === true &&
    peopleAccess(ctx.roles, ctx.permissions, undefined).resend
  )
}
export async function changeActivation(ctx: PeopleContext, row: Person) {
  const reviewed = row.account
  if (!reviewed || !activationAllowed(ctx, row)) throw new Error('denied')
  const { client, session, signal } = ctx
  const page = await readAccounts(client, session, row.id, 0, signal)
  const [current] = page.rows
  if (
    page.total !== 1 ||
    page.rows.length !== 1 ||
    !current?.account ||
    current.id !== row.id ||
    !activationAllowed(ctx, current) ||
    reviewed.active !== current.account.active
  )
    throw new Error('changed')
  await rpc(ctx, 'set_user_active', { p_user_id: row.id, p_active: !reviewed.active })
  await assertCurrent(client, session)
  signal.throwIfAborted()
}
// The general CV grant never implies access to another person's certificates.
export function certificateAllowed(ctx: PeopleContext, row: Person) {
  const roles = row.account?.roles ?? []
  return (
    evidenceAllowed(ctx, row) &&
    ctx.permissions.includes('users.roles.manage') &&
    roles.some((role) => role === 'lecturer' || role === 'senior_lecturer') &&
    (ctx.roles.some((role) => role === 'admin' || role === 'owner') ||
      (ctx.roles.includes('management') &&
        !roles.some((role) => role === 'management' || role === 'admin' || role === 'owner')))
  )
}
export async function delegatedTarget(ctx: PeopleContext, row: Person) {
  if (!evidenceAllowed(ctx, row)) throw new Error('denied')
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const data = await withReadRetry(
    async () => {
      const { data, error, status } = await client
        .rpc('commercial_people', {})
        .select('id')
        .eq('id', id.parse(row.id))
        .limit(1)
        .setHeader('Authorization', 'Bearer ' + session.access_token)
        .abortSignal(signal)
      signal.throwIfAborted()
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
  const [target] = z.array(z.object({ id })).max(1).parse(data)
  return target?.id === row.id
}
export async function managedFiles(ctx: PeopleContext, row: Person, kind: ProfileFile['kind']) {
  if (!evidenceAllowed(ctx, row) || (kind === 'certificate' && !certificateAllowed(ctx, row)))
    throw new Error('denied')
  await assertCurrent(ctx.client, ctx.session)
  return readProfileFiles(ctx.client, ctx.session, kind, ctx.signal, row.id)
}
export async function managedTopics(ctx: PeopleContext, row: Person) {
  if (!evidenceAllowed(ctx, row)) throw new Error('denied')
  await assertCurrent(ctx.client, ctx.session)
  return qualificationTopics(ctx.client, ctx.session, ctx.signal, row.id)
}
export async function changeManagedTopic(ctx: PeopleContext, row: Person, topic: string, selected: boolean) {
  if (!(await delegatedTarget(ctx, row))) throw new Error('denied')
  const { rows, options } = await managedTopics(ctx, row)
  const allowed = selected
    ? options.some((item) => item.id === topic)
    : rows.some((item) => item.id === topic && !item.verified)
  if (!allowed) throw new Error('changed')
  await rpc(ctx, 'set_lecturer_expertise', {
    p_user_id: row.id,
    p_topic_id: id.parse(topic),
    p_selected: selected,
  })
}
export async function managedReview(ctx: PeopleContext, row: Person, topic: string) {
  if (!evidenceAllowed(ctx, row)) throw new Error('denied')
  const review = reviewSchema.parse(
    await readRpc(ctx, 'qualification_review', { p_user_id: id.parse(row.id), p_topic_id: id.parse(topic) }),
  )
  if (review.user_id !== row.id || review.topic_id !== topic) throw new Error('person_mismatch')
  return review
}
export async function attestQualification(
  ctx: PeopleContext,
  row: Person,
  current: Review,
  decision: 'attest' | 'evidence' | 'revoke',
  until: string,
  request: string,
) {
  if (
    !evidenceAllowed(ctx, row) ||
    current.user_id !== row.id ||
    (decision === 'evidence' && !current.evidence)
  )
    throw new Error('denied')
  const verified = decision !== 'revoke'
  const expiry = verified && until ? z.iso.datetime({ offset: true }).parse(until) : null
  if (expiry && Date.parse(expiry) <= Date.now()) throw new Error('expired')
  const result = reviewSchema.parse(
    await rpc(ctx, 'attest_qualification', {
      p_user_id: row.id,
      p_topic_id: current.topic_id,
      p_verified: verified,
      p_valid_until: expiry,
      p_evidence_id: decision === 'evidence' ? current.evidence!.id : null,
      p_expected_version: current.version,
      p_request_id: id.parse(request),
    }),
  )
  if (
    result.user_id !== row.id ||
    result.topic_id !== current.topic_id ||
    result.version !== current.version + 1 ||
    result.verified !== verified ||
    result.evidence?.id !== current.evidence?.id ||
    (expiry
      ? !result.valid_until || Date.parse(result.valid_until) !== Date.parse(expiry)
      : result.valid_until !== null)
  )
    throw new Error('changed')
  return result
}
export async function delegatedUpload(
  ctx: PeopleContext,
  row: Person,
  kind: ProfileFile['kind'],
  file: File,
  request: string,
  config: { supabaseUrl: string; supabasePublishableKey: string },
) {
  if ((kind === 'certificate' && !certificateAllowed(ctx, row)) || !(await delegatedTarget(ctx, row)))
    throw new Error('denied')
  return uploadDocument(
    ctx.client,
    ctx.session,
    config,
    { scope: 'personal', kind, ownerId: row.id },
    file,
    request,
    ctx.signal,
  )
}
