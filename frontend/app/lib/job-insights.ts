import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { sessionRequest } from './order-request'
import { fetchPortalQuery, invalidatePortalQueries } from './query-client'

const INSIGHTS_TTL_MS = 30_000
const FAVOURITES_CACHE_PREFIX = 'favourites:'
const RECOMMENDED_JOBS_CACHE_KEY = 'recommended-jobs'
const WAITLIST_CACHE_PREFIX = 'waitlist:'

export type JobInsightsContext = {
  client: SupabaseClient
  session: Session
  signal: AbortSignal
}

export const recommendedJobSchema = z.object({
  id: z.uuid(),
  title: z.string(),
  customer: z.string(),
  starts_at: z.string(),
  time_zone: z.string(),
  topic_matches: z.int().nonnegative(),
  favourite_topic: z.boolean(),
  favourite_customer: z.boolean(),
})

export const favouriteItemSchema = z.object({
  kind: z.enum(['topic', 'organisation']),
  id: z.uuid(),
  label: z.string(),
  created_at: z.string(),
})

export const favouriteOrganisationSchema = z.object({
  id: z.uuid(),
  label: z.string(),
})

export const favouritesPayloadSchema = z.object({
  items: z.array(favouriteItemSchema),
  organisations: z.array(favouriteOrganisationSchema),
})

export const waitlistEntrySchema = z.object({
  job_id: z.uuid(),
  title: z.string(),
  joined: z.boolean(),
  available: z.boolean(),
  can_join: z.boolean(),
  joined_at: z.string().optional(),
})

export type RecommendedJob = z.infer<typeof recommendedJobSchema>
export type FavouriteKind = FavouriteItem['kind']
export type FavouriteItem = z.infer<typeof favouriteItemSchema>
export type FavouriteOrganisation = z.infer<typeof favouriteOrganisationSchema>
export type FavouritesPayload = z.infer<typeof favouritesPayloadSchema>
export type WaitlistEntry = z.infer<typeof waitlistEntrySchema>

const favouriteKindSchema = z.enum(['topic', 'organisation'])
const searchSchema = z
  .string()
  .trim()
  .max(100)
  .refine((value) => !value.includes('\0'), 'invalid_search')

export function readRecommendedJobs(ctx: JobInsightsContext, force = false): Promise<RecommendedJob[]> {
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: RECOMMENDED_JOBS_CACHE_KEY,
      ttlMs: INSIGHTS_TTL_MS,
      force,
      signal: ctx.signal,
    },
    async (signal) => {
      const raw = await sessionRequest(ctx.client, ctx.session, 'recommended_jobs', {}, signal)
      return z.array(recommendedJobSchema).parse(raw)
    },
  )
}

export function readMyFavourites(
  ctx: JobInsightsContext,
  search = '',
  force = false,
): Promise<FavouritesPayload> {
  const normalizedSearch = searchSchema.parse(search)
  const key = FAVOURITES_CACHE_PREFIX + normalizedSearch.toLowerCase()
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key,
      ttlMs: INSIGHTS_TTL_MS,
      force,
      signal: ctx.signal,
    },
    async (signal) => {
      const args = normalizedSearch ? { p_search: normalizedSearch } : {}
      const raw = await sessionRequest(ctx.client, ctx.session, 'my_favourites', args, signal)
      return favouritesPayloadSchema.parse(raw)
    },
  )
}

export async function toggleFavourite(
  ctx: JobInsightsContext,
  kind: FavouriteKind,
  id: string,
  enabled: boolean,
): Promise<boolean> {
  const parsedKind = favouriteKindSchema.parse(kind)
  const parsedId = z.uuid().parse(id)
  const parsedEnabled = z.boolean().parse(enabled)
  const raw = await sessionRequest(
    ctx.client,
    ctx.session,
    'set_favourite',
    {
      p_kind: parsedKind,
      p_id: parsedId,
      p_enabled: parsedEnabled,
    },
    ctx.signal,
  )
  invalidatePortalQueries(FAVOURITES_CACHE_PREFIX)
  invalidatePortalQueries(RECOMMENDED_JOBS_CACHE_KEY)
  return z.boolean().parse(raw)
}

export function readMyWaitlist(ctx: JobInsightsContext, force = false): Promise<WaitlistEntry[]> {
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: WAITLIST_CACHE_PREFIX,
      ttlMs: INSIGHTS_TTL_MS,
      force,
      signal: ctx.signal,
    },
    async (signal) => {
      const raw = await sessionRequest(ctx.client, ctx.session, 'my_job_waitlist', {}, signal)
      return z.array(waitlistEntrySchema).parse(raw)
    },
  )
}

export function readJobWaitlist(
  ctx: JobInsightsContext,
  jobId: string,
  force = false,
): Promise<WaitlistEntry> {
  const parsedJobId = z.uuid().parse(jobId)
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: `${WAITLIST_CACHE_PREFIX}job:${parsedJobId}`,
      ttlMs: INSIGHTS_TTL_MS,
      force,
      signal: ctx.signal,
    },
    async (signal) => {
      const raw = await sessionRequest(
        ctx.client,
        ctx.session,
        'job_waitlist',
        { p_job_id: parsedJobId },
        signal,
      )
      return waitlistEntrySchema.parse(raw)
    },
  )
}

export async function setJobWaitlist(
  ctx: JobInsightsContext,
  jobId: string,
  join: boolean,
): Promise<WaitlistEntry> {
  const parsedJobId = z.uuid().parse(jobId)
  const parsedJoin = z.boolean().parse(join)
  const raw = await sessionRequest(
    ctx.client,
    ctx.session,
    'set_job_waitlist',
    {
      p_job_id: parsedJobId,
      p_join: parsedJoin,
    },
    ctx.signal,
  )
  invalidatePortalQueries(WAITLIST_CACHE_PREFIX)
  return waitlistEntrySchema.parse(raw)
}

export function leaveJobWaitlist(ctx: JobInsightsContext, jobId: string): Promise<WaitlistEntry> {
  return setJobWaitlist(ctx, jobId, false)
}
