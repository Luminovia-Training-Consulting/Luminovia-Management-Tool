import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { uuid as identity } from '../../shared/wire/zod-primitives'
import { deCollator, getDateTimeFormatter } from './format-cache'
import { assertCurrent } from './portal-setup'
import { fetchPortalQuery } from './query-client'
import { withReadRetry } from './read-retry'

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
  return withReadRetry(
    async () => {
      signal.throwIfAborted()
      const { data, error } = await client
        .rpc('session_directory', args)
        .setHeader('Authorization', 'Bearer ' + session.access_token)
        .abortSignal(signal)
      signal.throwIfAborted()
      if (error) throw error
      return data
    },
    { signal },
  )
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
      getDateTimeFormatter('de', { timeZone: fields.zone })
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

/** Saves only display_name via save_profile_display_name for guest and participant-only accounts. */
export async function updateProfileDisplayName(
  client: SupabaseClient,
  session: Session,
  displayName: string,
  signal: AbortSignal,
): Promise<string> {
  const trimmed = displayName.trim()
  if (!trimmed || trimmed.length > 120 || trimmed.includes('\0')) throw new Error('profile_invalid')
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('save_profile_display_name', { p_display_name: trimmed })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  const saved = z.string().parse(data)
  if (saved !== trimmed) throw new Error('profile_unconfirmed')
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
export async function readProfileRoles(client: SupabaseClient, session: Session, signal: AbortSignal) {
  return fetchPortalQuery(
    { userId: session.user.id, key: 'profile:roles', ttlMs: 60_000, signal },
    async (reqSignal) =>
      z
        .array(z.string())
        .parse(await directory(client, session, { p_lookup: 'roles', user: session.user.id }, reqSignal)),
  )
}

export function hasProfileDocuments(roles: readonly string[]) {
  return roles.some((role) => role !== 'guest' && role !== 'participant')
}
export type ProfileTopic = z.infer<typeof topic>
export async function readTopics(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
  parents = false,
) {
  return fetchPortalQuery(
    { userId: session.user.id, key: 'taxonomy:profile-topics:' + String(parents), ttlMs: 45_000, signal },
    (reqSignal) => collect(client, session, reqSignal, { p_lookup: 'topics', parents }, topic, (r) => r.id),
  )
}

export async function readQualificationDirectory(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
  knownRoles?: readonly string[],
) {
  const roles = knownRoles ?? (await readProfileRoles(client, session, signal))
  if (!roles.some((role) => ['lecturer', 'senior_lecturer', 'admin', 'owner', 'management'].includes(role)))
    return { rows: [], options: [] }
  return qualificationTopics(client, session, signal, session.user.id)
}
export async function qualificationTopics(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
  actor: string,
) {
  identity.parse(actor)
  const rows = await collect(
    client,
    session,
    signal,
    { p_lookup: 'expertise', user: actor },
    expertise,
    (r) => r.topic_id,
  )
  if (rows.some((row) => row.user_id !== actor)) throw new Error('profile_actor')
  const topics = await readTopics(client, session, signal)
  const labels = new Map(topics.map((item) => [item.id, item]))
  const selected = new Set(rows.map((row) => row.topic_id))
  const options = topics
    .filter((row) => !row.archived_at && !selected.has(row.id))
    .map((row) => ({ id: row.id, title: row.label_de || row.label_en }))
    .sort((a, b) => deCollator.compare(a.title, b.title))
  const assignments = rows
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
    .sort((a, b) => deCollator.compare(a.title, b.title))
  return { rows: assignments, options }
}

export async function selectExpertise(
  client: SupabaseClient,
  session: Session,
  topicId: string,
  selected: boolean,
  signal: AbortSignal,
) {
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { error } = await client
    .rpc('save_own_expertise', { p_topic_id: identity.parse(topicId), p_selected: selected })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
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
export type DocumentCursor = { at: string; id: string }
export function ensureProgress(last: DocumentCursor | undefined, current: DocumentCursor) {
  if (!last) return
  // Millisecond rounding alone can reject a valid microsecond boundary.
  const micros = (at: string) => Number((at.match(/\.(\d+)/)?.[1] ?? '').padEnd(6, '0').slice(3, 6))
  const delta = Date.parse(last.at) - Date.parse(current.at) || micros(last.at) - micros(current.at)
  if (last.id === current.id || delta < 0 || (delta === 0 && current.id >= last.id))
    throw new Error('profile_cursor')
}
export async function readProfileFiles(
  client: SupabaseClient,
  session: Session,
  kind: ProfileFile['kind'],
  signal: AbortSignal,
  owner = session.user.id,
) {
  identity.parse(owner)
  const rows: ProfileFile[] = []
  const seen = new Set<string>()
  for (;;) {
    signal.throwIfAborted()
    const last = rows.at(-1)
    const { data, error } = await client
      .rpc('document_index', {
        p_lookup: 'page',
        owner,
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
      const previous = rows.at(-1)
      ensureProgress(previous && { at: previous.created_at, id: previous.id }, {
        at: row.created_at,
        id: row.id,
      })
      if (row.kind !== kind || row.owner_id !== owner || seen.has(row.id)) throw new Error('profile_file')
      seen.add(row.id)
      rows.push(row)
    }
    if (page.length < 250) return rows
  }
}

const profileDetails = z.object({
  country: z.string(),
  teaching_experience: z.string(),
  languages: z.array(z.string()),
  labels: z.array(z.string()),
  teaching_minutes: z.number().int().nullable(),
})
export type ProfileDetails = z.infer<typeof profileDetails>
export interface ProfileDetailsInput {
  country: string
  teaching_experience: string
  languages: string[]
  labels: string[]
}

function normalizeDetailList(values: readonly string[], limit: number, maxWidth: number) {
  const deduped = new Map<string, string>()
  for (const raw of values) {
    const cleaned = raw.trim()
    if (!cleaned) continue
    if (cleaned.length > maxWidth || /[\p{Cc}]/u.test(cleaned)) throw new Error('profile_details_invalid')
    const key = cleaned.toLowerCase()
    const current = deduped.get(key)
    if (!current || cleaned < current) deduped.set(key, cleaned)
  }
  if (deduped.size > limit) throw new Error('profile_details_invalid')
  return Array.from(deduped.values())
}

/** Reads own extended profile details (country, languages, experience, labels, teaching minutes). */
export async function readOwnProfileDetails(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
): Promise<ProfileDetails> {
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('own_profile_details', {})
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  return profileDetails.parse(data)
}

/** Saves own extended profile details matching Rust save_profile_details validation bounds. */
export async function saveOwnProfileDetails(
  client: SupabaseClient,
  session: Session,
  input: ProfileDetailsInput,
  signal: AbortSignal,
): Promise<void> {
  const country = input.country.trim()
  const teaching_experience = input.teaching_experience
  if (country.length > 100 || teaching_experience.length > 4000) throw new Error('profile_details_invalid')
  const payload = {
    country,
    teaching_experience,
    languages: normalizeDetailList(input.languages, 15, 50),
    labels: normalizeDetailList(input.labels, 20, 40),
  }
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { error } = await client
    .rpc('save_profile_details', { p_payload: payload })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
}
