import { z } from 'zod'
import { type AdminContext, requireAdminRoute } from './admin'
import {
  deletableKindPluralLabels,
  deletionAccessSchema,
  deletionReceiptSchema,
  deletionRequest,
  isDeletableKind,
  resumeEntityDeletion,
} from './entity-removal'
import { withReadRetry } from './read-retry'

const kind = z.string().regex(/^[a-z_]{1,40}$/)
const access = deletionAccessSchema.extend({ kinds: z.array(kind) })
const receipt = deletionReceiptSchema.extend({
  operation_id: z.guid(),
  kind,
  id: z.guid(),
})
const operations = z.object({ items: z.array(receipt).max(50000) })
const resources = z.object({
  items: z
    .array(
      z.object({
        id: z.guid(),
        kind,
        label: z.string(),
        owner_label: z.string().nullable(),
        can_delete: z.boolean().optional(),
      }),
    )
    .max(25),
  next_cursor: z.guid().nullable(),
})
export type Receipt = z.infer<typeof receipt>
export type ResourcePage = z.infer<typeof resources>

// Only the three read operations. Single-operation execution, preview and confirmation are intentionally absent.
async function get(
  ctx: AdminContext,
  resource: 'access' | 'operations' | 'resources',
  query?: URLSearchParams,
) {
  requireAdminRoute(ctx, '/admin/deletions')
  try {
    return await withReadRetry(() => deletionRequest(ctx, resource + (query ? '?' + query.toString() : '')), {
      signal: ctx.signal,
    })
  } catch (error) {
    const status = (error as { context?: { status?: number } } | null)?.context?.status
    throw new Error(status === 403 ? 'denied' : 'unavailable', { cause: error })
  }
}

async function types(ctx: AdminContext) {
  const info = access.parse(await get(ctx, 'access'))
  if (!info.can_admin) throw new Error('denied')
  return info.kinds
}

export async function deletionStatus(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/deletions')
  const [accessResult, operationsResult] = await Promise.allSettled([
    get(ctx, 'access'),
    get(ctx, 'operations'),
  ])
  if (accessResult.status === 'rejected') throw accessResult.reason
  const info = access.parse(accessResult.value)
  if (!info.can_admin) throw new Error('denied')
  if (operationsResult.status === 'rejected') throw operationsResult.reason
  const { items } = operations.parse(operationsResult.value)
  return { kinds: info.kinds, items }
}

export async function resumeDeletionOperation(ctx: AdminContext, row: Receipt) {
  requireAdminRoute(ctx, '/admin/deletions')
  if (!isDeletableKind(row.kind) || row.status === 'completed') throw new Error('denied')
  return resumeEntityDeletion(ctx, row.kind, row)
}

export async function deletionResources(ctx: AdminContext, selected: string, query: string, cursor?: string) {
  const kinds = await types(ctx)
  if (!kinds.includes(selected)) throw new Error('denied')
  const args = new URLSearchParams({
    kind: selected,
    q: z.string().max(120).parse(query.trim()),
    limit: '25',
  })
  if (cursor) args.set('cursor', z.guid().parse(cursor))
  const page = resources.parse(await get(ctx, 'resources', args))
  if (
    page.items.some((item) => item.kind !== selected || item.id === cursor) ||
    new Set(page.items.map((row) => row.id)).size !== page.items.length ||
    (page.next_cursor && page.next_cursor !== page.items.at(-1)?.id)
  )
    throw new Error('changed')
  return page
}

export const kindNames: Record<string, string> = deletableKindPluralLabels
