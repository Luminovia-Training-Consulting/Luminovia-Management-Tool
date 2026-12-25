import { z } from 'zod'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  cursorPageSchema,
  instant,
  nonNegativeInt,
  personRefSchema,
  positiveInt,
  uuid,
} from '../../shared/wire/zod-primitives'
import { readJob } from './jobs'
import { sessionRequest } from './order-request'
import { invalidatePortalQueriesForUser, portalDomainKey, swrPortalQuery } from './query-client'
import { safeRandomUuid } from './random-uuid'

export type BoardContext = {
  client: SupabaseClient
  session: Session
  permissions: readonly string[]
  signal: AbortSignal
}
export const columns = ['draft', 'published', 'filled', 'archived'] as const
export const boardPageLimit = 50
const boardCacheTtlMs = 20_000
const boardLecturer = personRefSchema
const offer = z.object({
  id: uuid,
  title: z.string(),
  status: z.enum(columns),
  version: nonNegativeInt,
  capacity: positiveInt,
  confirmed_count: nonNegativeInt,
  created_at: instant.optional(),
  course_run_id: uuid.nullish(),
  assigned_lecturers: z.array(z.object({ id: uuid, name: z.string() })).default([]),
  can_transition: z.boolean(),
})
const boardPageOffer = z
  .object({
    id: uuid,
    title: z.string(),
    status: z.enum(columns),
    version: nonNegativeInt,
    capacity: positiveInt,
    confirmed_count: nonNegativeInt,
    created_at: instant,
    course_run_id: uuid.nullable(),
    assigned_lecturers: z.array(boardLecturer).default([]),
    can_transition: z.boolean(),
  })
  .transform((row) => ({
    ...row,
    assigned_lecturers: row.assigned_lecturers.map((person) => ({
      id: person.id,
      name: person.display_name,
    })),
  }))
const boardPageSchema = cursorPageSchema(boardPageOffer, 100).extend({
  lecturers: z.array(boardLecturer).max(500).default([]),
})
export type Offer = z.infer<typeof offer>
export type BoardLecturer = z.infer<typeof boardLecturer>
export type BoardPageParams = {
  limit?: number
  before_at?: string | null
  before_id?: string | null
  status?: Offer['status'] | null
  search?: string | null
  lecturer_id?: string | null
  include_lecturers?: boolean
}
export type BoardReadOptions<T> = {
  force?: boolean
  onBackgroundUpdate?: (value: T) => void
}
export type BoardPageResult = z.infer<typeof boardPageSchema>
export type Move = { offer: Offer; target: Exclude<Offer['status'], 'filled'>; key: string }
export function moveRequest(card: Offer, target: string, previous?: Move): Move {
  if (
    !card.can_transition ||
    card.status === 'filled' ||
    card.confirmed_count !== 0 ||
    target === card.status
  )
    throw new Error('board_locked')
  const next = z.enum(['draft', 'published', 'archived']).parse(target)
  return previous &&
    previous.offer.id === card.id &&
    previous.offer.version === card.version &&
    previous.target === next
    ? previous
    : { offer: card, target: next, key: safeRandomUuid() }
}
async function requireManager(ctx: BoardContext) {
  if (!ctx.permissions.includes('jobs.manage')) {
    throw Object.assign(new Error('board_denied'), { code: '42501' })
  }
}
export async function readBoard(ctx: BoardContext, options: BoardReadOptions<Offer[]> = {}) {
  await requireManager(ctx)
  const { client, session, signal } = ctx
  const logicalKey = 'orders:job_board:all'
  if (options.force) invalidatePortalQueriesForUser(session.user.id, logicalKey)
  const loader = async (reqSignal: AbortSignal) => {
    const rows = z.array(offer).parse(await sessionRequest(client, session, 'job_board', {}, reqSignal))
    if (new Set(rows.map((item) => item.id)).size !== rows.length) throw new Error('board_duplicate')
    return rows
  }
  return swrPortalQuery(
    portalDomainKey(session.user.id, logicalKey),
    boardCacheTtlMs,
    loader,
    options.onBackgroundUpdate,
    signal,
  )
}
export async function readBoardPage(
  ctx: BoardContext,
  params: BoardPageParams = {},
  options: BoardReadOptions<BoardPageResult> = {},
): Promise<BoardPageResult> {
  await requireManager(ctx)
  const { client, session, signal } = ctx
  const normalizedLimit = params.limit ?? boardPageLimit
  const normalizedSearch = params.search?.trim() || ''
  const loader = async (reqSignal: AbortSignal) => {
    const data = boardPageSchema.parse(
      await sessionRequest(
        client,
        session,
        'job_board_page',
        {
          p_limit: normalizedLimit,
          ...(params.before_at ? { p_before_at: params.before_at } : {}),
          ...(params.before_id ? { p_before_id: params.before_id } : {}),
          ...(params.status ? { p_status: params.status } : {}),
          ...(normalizedSearch ? { p_search: normalizedSearch } : {}),
          ...(params.lecturer_id ? { p_lecturer_id: params.lecturer_id } : {}),
          ...(params.include_lecturers !== undefined
            ? { p_include_lecturers: params.include_lecturers }
            : {}),
        },
        reqSignal,
      ),
    )
    if (new Set(data.items.map((item) => item.id)).size !== data.items.length)
      throw new Error('board_duplicate')
    if (data.has_more && (!data.next_before_at || !data.next_before_id))
      throw new Error('board_cursor_invalid')
    return data
  }
  if (params.before_at || params.before_id) {
    return loader(signal)
  }
  const logicalKey = `orders:job_board_page:${JSON.stringify({
    l: normalizedLimit,
    s: params.status ?? '',
    q: normalizedSearch,
    t: params.lecturer_id ?? '',
    i: params.include_lecturers ?? null,
  })}`
  if (options.force) invalidatePortalQueriesForUser(session.user.id, 'orders:job_board_page:')
  return swrPortalQuery(
    portalDomainKey(session.user.id, logicalKey),
    boardCacheTtlMs,
    loader,
    options.onBackgroundUpdate,
    signal,
  )
}
export async function transition(ctx: BoardContext, move: Move, prefetchedBoard?: readonly Offer[]) {
  if (prefetchedBoard) {
    await requireManager(ctx)
  }
  const board = prefetchedBoard ?? (await readBoard(ctx, { force: true }))
  let current = board.find((row) => row.id === move.offer.id)
  if (!current && board.length === 500) {
    try {
      const page = await readBoardPage(ctx, {
        limit: 100,
        status: move.offer.status,
        search: move.offer.title,
      })
      current = page.items.find((row) => row.id === move.offer.id)
    } catch {
      current = undefined
    }
  }
  if (
    !current ||
    current.version !== move.offer.version ||
    current.status !== move.offer.status ||
    current.title !== move.offer.title
  )
    throw new Error('board_stale')
  moveRequest(current, move.target, move)
  const result = await sessionRequest(
    ctx.client,
    ctx.session,
    'manage_job_offer',
    {
      p_job_id: current.id,
      p_action: move.target,
      p_expected_version: current.version,
      p_request_id: z.uuid().parse(move.key),
      p_payload: {},
    },
    ctx.signal,
  )
  if (result !== current.id) throw new Error('board_unconfirmed')
}

const withdrawal = z.object({
  id: z.uuid(),
  claim_id: z.uuid(),
  job_id: z.uuid(),
  job_title: z.string(),
  lecturer_id: z.uuid(),
  lecturer_name: z.string(),
  status: z.string(),
  reason: z.string(),
  can_review: z.boolean(),
  created_at: z.iso.datetime({ offset: true }),
})
export type WithdrawalCase = z.infer<typeof withdrawal>

export async function pendingWithdrawals(ctx: BoardContext, job?: string) {
  await requireManager(ctx)
  return listWithdrawals(ctx, job)
}

export async function boardTarget(ctx: BoardContext, raw: unknown, withdrawal?: unknown) {
  const job = z.uuid().parse(raw).toLowerCase()
  const requested = withdrawal === undefined ? undefined : z.uuid().parse(withdrawal).toLowerCase()
  await requireManager(ctx)
  const [detail, requests] = await Promise.all([
    readJob(ctx.client, ctx.session, job, ctx.signal),
    listWithdrawals(ctx, job),
  ])
  if (detail.dispatch_only) throw Object.assign(new Error('board_denied'), { code: '42501' })
  return { detail, requests, requested, ctx }
}

async function listWithdrawals(ctx: BoardContext, job?: string) {
  const { client, session, signal } = ctx
  const data = z
    .object({ can_review: z.literal(true), items: z.array(withdrawal).max(200) })
    .parse(
      await sessionRequest(
        client,
        session,
        'assignment_withdrawals',
        { p_job_id: job ? z.uuid().parse(job) : null },
        signal,
      ),
    )
  return {
    items: data.items.filter(
      (item) =>
        item.status === 'pending' &&
        item.can_review &&
        item.lecturer_id !== session.user.id &&
        (!job || item.job_id === job),
    ),
    limited: data.items.length === 200,
  }
}

export async function decideWithdrawal(
  ctx: BoardContext,
  item: WithdrawalCase,
  approve: boolean,
  reason: string,
  key: string,
) {
  const p_reason = z
    .string()
    .trim()
    .min(5)
    .max(1000)
    .regex(/^[^\0]+$/)
    .parse(reason)
  const { items } = await pendingWithdrawals(ctx, item.job_id)
  const current = items.find((row) => row.id === item.id)
  if (
    !current ||
    current.claim_id !== item.claim_id ||
    current.lecturer_id !== item.lecturer_id ||
    current.reason !== item.reason
  )
    throw new Error('board_stale')
  return z
    .object({ id: z.literal(item.id), status: z.literal(approve ? 'approved' : 'rejected') })
    .parse(
      await sessionRequest(
        ctx.client,
        ctx.session,
        'review_assignment_withdrawal',
        { p_withdrawal_id: item.id, p_approve: approve, p_reason, p_request_id: z.uuid().parse(key) },
        ctx.signal,
      ),
    )
}
