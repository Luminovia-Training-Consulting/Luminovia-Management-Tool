import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'

const identity = z.uuid()
const profile = z.object({
  id: identity,
  active: z.literal(true),
  display_name: z.string(),
  luminovia_user_id: z.string().nullable(),
  bio_de: z.string().nullable(),
  bio_en: z.string().nullable(),
  phone: z.string().nullable(),
  time_zone: z.string().nullable(),
})
export type Profile = z.infer<typeof profile>
export interface ProfileFields {
  name: string
  biography: string
  phone: string
  zone: string
}
export function editableProfile(row: Profile): ProfileFields {
  return {
    name: row.display_name,
    biography: row.bio_de?.trim() || row.bio_en?.trim() || '',
    phone: row.phone ?? '',
    zone: row.time_zone ?? '',
  }
}
export function profilePatch(row: Profile, fields: ProfileFields) {
  const prior = editableProfile(row)
  const patch: Partial<Record<'display_name' | 'bio_de' | 'bio_en' | 'phone' | 'time_zone', string>> = {}
  if (fields.name.trim() !== prior.name) patch.display_name = fields.name.trim()
  if (fields.biography !== prior.biography) patch.bio_de = patch.bio_en = fields.biography
  if (fields.phone !== prior.phone) patch.phone = fields.phone
  if (fields.zone !== prior.zone) patch.time_zone = fields.zone
  return patch
}

function checkedProfile(data: unknown, actor: string) {
  const record = profile.parse(data)
  if (record.id !== actor) throw new Error('profile_actor')
  return record
}
async function directory(
  client: SupabaseClient,
  session: Session,
  args: Record<string, unknown>,
  signal: AbortSignal,
) {
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('session_directory', args)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  return data
}
export async function readProfile(client: SupabaseClient, session: Session, signal: AbortSignal) {
  return checkedProfile(
    await directory(client, session, { p_lookup: 'profile', user: session.user.id, details: true }, signal),
    session.user.id,
  )
}

/** The server takes only p_payload. Check fields being replaced against a fresh snapshot and preserve all others. */
export async function updateProfile(
  client: SupabaseClient,
  session: Session,
  original: Profile,
  fields: ProfileFields,
  signal: AbortSignal,
) {
  if (original.id !== session.user.id) throw new Error('profile_actor')
  const patch = profilePatch(original, fields)
  if (!Object.keys(patch).length) return original
  if (
    !fields.name.trim() ||
    fields.name.trim().length > 120 ||
    fields.biography.length > 4000 ||
    fields.phone.length > 50
  )
    throw new Error('profile_invalid')
  if (patch.time_zone !== undefined) {
    try {
      new Intl.DateTimeFormat('de', { timeZone: fields.zone })
    } catch {
      throw new Error('profile_invalid')
    }
  }
  const fresh = await readProfile(client, session, signal)
  const changed = Object.keys(patch) as Array<keyof typeof patch>
  if (changed.some((key) => fresh[key] !== original[key])) throw new Error('profile_conflict')
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('save_account_profile', { p_payload: patch })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  const saved = checkedProfile(data?.profile, session.user.id)
  if (changed.some((key) => saved[key] !== patch[key])) throw new Error('profile_unconfirmed')
  await assertCurrent(client, session)
  return saved
}

const topic = z.object({
  id: identity,
  label_de: z.string(),
  label_en: z.string(),
  archived_at: z.string().nullable(),
})
const expertise = z.object({
  user_id: identity,
  topic_id: identity,
  verified: z.boolean(),
  valid_until: z.string().nullable(),
})
export type Qualification = {
  id: string
  title: string
  archived: boolean
  verified: boolean
  validUntil: string | null
}

async function collect<T>(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
  args: Record<string, unknown>,
  schema: z.ZodType<T>,
  key: (item: T) => string,
) {
  let after: string | undefined
  const rows: T[] = []
  for (;;) {
    const page = z
      .array(schema)
      .max(500)
      .parse(await directory(client, session, { ...args, after }, signal))
    for (const row of page) {
      const cursor = key(row)
      if (after && cursor <= after) throw new Error('profile_cursor')
      rows.push(row)
      after = cursor
    }
    if (page.length < 500) return rows
  }
}
export async function readQualifications(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
): Promise<Qualification[]> {
  const actor = session.user.id
  const roles = z
    .array(z.string())
    .parse(await directory(client, session, { p_lookup: 'roles', user: actor }, signal))
  if (!roles.some((role) => ['lecturer', 'senior_lecturer', 'admin'].includes(role))) return []
  const rows = await collect(
    client,
    session,
    signal,
    { p_lookup: 'expertise', user: actor },
    expertise,
    (r) => r.topic_id,
  )
  if (rows.some((row) => row.user_id !== actor)) throw new Error('profile_actor')
  if (!rows.length) return []
  const topics = await collect(
    client,
    session,
    signal,
    { p_lookup: 'topics', parents: false },
    topic,
    (r) => r.id,
  )
  const labels = new Map(topics.map((item) => [item.id, item]))
  return rows
    .map((row) => {
      const item = labels.get(row.topic_id)
      return {
        id: row.topic_id,
        title: item?.label_de || item?.label_en || 'Thema nicht verfügbar',
        archived: !!item?.archived_at,
        verified: row.verified,
        validUntil: row.valid_until,
      }
    })
    .sort((a, b) => a.title.localeCompare(b.title, 'de'))
}

const file = z.object({
  id: identity,
  owner_id: identity,
  scope: z.literal('personal'),
  kind: z.enum(['cv', 'certificate']),
  status: z.string(),
  original_name: z.string(),
  current_version_id: identity.nullable(),
  created_at: z.iso.datetime({ offset: true }),
  deleted_at: z.null(),
})
export type ProfileFile = z.infer<typeof file>
export async function readProfileFiles(
  client: SupabaseClient,
  session: Session,
  kind: ProfileFile['kind'],
  signal: AbortSignal,
) {
  const rows: ProfileFile[] = []
  const seen = new Set<string>()
  for (;;) {
    signal.throwIfAborted()
    const last = rows.at(-1)
    const { data, error } = await client
      .rpc('document_index', {
        p_lookup: 'page',
        owner: session.user.id,
        kind,
        before_at: last?.created_at,
        before_id: last?.id,
      })
      .setHeader('Authorization', 'Bearer ' + session.access_token)
      .abortSignal(signal)
    signal.throwIfAborted()
    if (error) throw error
    const page = z.array(file).max(250).parse(data)
    for (const row of page) {
      if (row.kind !== kind || row.owner_id !== session.user.id || seen.has(row.id))
        throw new Error('profile_file')
      seen.add(row.id)
      rows.push(row)
    }
    if (page.length < 250) return rows
  }
}
