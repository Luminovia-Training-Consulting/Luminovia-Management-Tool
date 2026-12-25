import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { sessionRequest } from './order-request'
import { fetchPortalQuery, invalidatePortalQueries } from './query-client'
import { safeRandomUuid } from './random-uuid'

export const availabilityKindSchema = z.enum(['available', 'unavailable'])
export type AvailabilityKind = z.infer<typeof availabilityKindSchema>

export const availabilityEntrySchema = z.object({
  id: z.uuid(),
  user_id: z.uuid(),
  kind: availabilityKindSchema,
  starts_at: z.string(),
  ends_at: z.string(),
  time_zone: z.string(),
  notes: z.string(),
  share_with_management: z.boolean(),
  version: z.int().nonnegative(),
  created_at: z.string(),
  updated_at: z.string(),
})
export type AvailabilityEntry = z.infer<typeof availabilityEntrySchema>

export const sharedAvailabilityEntrySchema = z.object({
  id: z.uuid(),
  user_id: z.uuid(),
  display_name: z.string(),
  kind: availabilityKindSchema,
  starts_at: z.string(),
  ends_at: z.string(),
  time_zone: z.string(),
})
export type SharedAvailabilityEntry = z.infer<typeof sharedAvailabilityEntrySchema>

export type AvailabilityContext = {
  client: SupabaseClient
  session: Session
  signal: AbortSignal
}

export type AvailabilityDraft = {
  id?: string
  version?: number
  kind: AvailabilityKind
  starts_at: string
  ends_at: string
  time_zone: string
  notes?: string
  share_with_management: boolean
}

export interface AvailabilitySummary {
  availableCount: number
  unavailableCount: number
  availableHours: number
  unavailableHours: number
}

const AVAILABILITY_CACHE_PREFIX = 'availability:'
const AVAILABILITY_TTL_MS = 30_000
const DAY_MS = 86_400_000
const MAX_MY_WINDOW_MS = 366 * DAY_MS
const MAX_SHARED_WINDOW_MS = 93 * DAY_MS

const availabilityDraftSchema = z.object({
  kind: availabilityKindSchema,
  starts_at: z.string().min(1),
  ends_at: z.string().min(1),
  time_zone: z.string().trim().min(1),
  notes: z.string().max(2000),
  share_with_management: z.boolean(),
})

function validateWindow(fromIso: string, toIso: string, maxMs: number): void {
  const fromMs = Date.parse(fromIso)
  const toMs = Date.parse(toIso)
  if (!Number.isFinite(fromMs) || !Number.isFinite(toMs) || fromMs >= toMs || toMs - fromMs > maxMs) {
    throw new Error('invalid_window')
  }
}

export async function readMyAvailability(
  ctx: AvailabilityContext,
  fromIso: string,
  toIso: string,
  force = false,
): Promise<AvailabilityEntry[]> {
  validateWindow(fromIso, toIso, MAX_MY_WINDOW_MS)
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: 'availability:mine:' + fromIso + ':' + toIso,
      ttlMs: AVAILABILITY_TTL_MS,
      force,
      signal: ctx.signal,
    },
    async (signal) => {
      const data = await sessionRequest(
        ctx.client,
        ctx.session,
        'my_availability',
        { p_from: fromIso, p_to: toIso },
        signal,
      )
      return z.array(availabilityEntrySchema).parse(data)
    },
  )
}

export async function readSharedAvailability(
  ctx: AvailabilityContext,
  fromIso: string,
  toIso: string,
  force = false,
): Promise<SharedAvailabilityEntry[]> {
  validateWindow(fromIso, toIso, MAX_SHARED_WINDOW_MS)
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: 'availability:shared:' + fromIso + ':' + toIso,
      ttlMs: AVAILABILITY_TTL_MS,
      force,
      signal: ctx.signal,
    },
    async (signal) => {
      const data = await sessionRequest(
        ctx.client,
        ctx.session,
        'shared_availability',
        { p_from: fromIso, p_to: toIso },
        signal,
      )
      return z.array(sharedAvailabilityEntrySchema).parse(data)
    },
  )
}

export async function saveAvailability(ctx: AvailabilityContext, draft: AvailabilityDraft): Promise<string> {
  const isNew = !draft.id?.trim()
  const p_id = isNew ? safeRandomUuid() : z.uuid().parse(draft.id!.trim())
  const p_version = isNew
    ? 0
    : z
        .int()
        .nonnegative()
        .parse(draft.version ?? 0)
  const p_payload = availabilityDraftSchema.parse({
    kind: draft.kind,
    starts_at: draft.starts_at,
    ends_at: draft.ends_at,
    time_zone: draft.time_zone,
    notes: draft.notes ?? '',
    share_with_management: draft.share_with_management,
  })
  const startMs = Date.parse(p_payload.starts_at)
  const endMs = Date.parse(p_payload.ends_at)
  if (!Number.isFinite(startMs) || !Number.isFinite(endMs) || startMs >= endMs) {
    throw new Error('invalid_time')
  }
  const saved = await sessionRequest(
    ctx.client,
    ctx.session,
    'save_lecturer_availability',
    { p_id, p_version, p_payload },
    ctx.signal,
  )
  invalidatePortalQueries(AVAILABILITY_CACHE_PREFIX)
  return z.uuid().parse(saved)
}

export async function removeAvailability(
  ctx: AvailabilityContext,
  id: string,
  version: number,
): Promise<void> {
  const p_id = z.uuid().parse(id)
  const p_version = z.int().nonnegative().parse(version)
  await sessionRequest(
    ctx.client,
    ctx.session,
    'remove_lecturer_availability',
    { p_id, p_version },
    ctx.signal,
  )
  invalidatePortalQueries(AVAILABILITY_CACHE_PREFIX)
}

function roundOneDecimal(value: number): number {
  return Math.round(value * 10) / 10
}

export function summarizeAvailability(
  entries: readonly Pick<AvailabilityEntry, 'kind' | 'starts_at' | 'ends_at'>[],
): AvailabilitySummary {
  let availableCount = 0
  let unavailableCount = 0
  let availableMs = 0
  let unavailableMs = 0
  for (const entry of entries) {
    const startMs = Date.parse(entry.starts_at)
    const endMs = Date.parse(entry.ends_at)
    const durationMs = Number.isFinite(startMs) && Number.isFinite(endMs) ? Math.max(0, endMs - startMs) : 0
    if (entry.kind === 'available') {
      availableCount++
      availableMs += durationMs
    } else {
      unavailableCount++
      unavailableMs += durationMs
    }
  }
  return {
    availableCount,
    unavailableCount,
    availableHours: roundOneDecimal(availableMs / 3_600_000),
    unavailableHours: roundOneDecimal(unavailableMs / 3_600_000),
  }
}
