import { z } from 'zod'
import type { AdminContext } from './admin'
import { kinds as documentKinds, statuses as documentStatuses } from './files'
import { assertCurrent } from './portal-setup'
import { scopedRpc } from './scoped-rpc'
import { formatBytesDe } from './format-cache'

export const SYSTEM_OVERVIEW_TIMEOUT_MS = 20_000

const storageByKindSchema = z.object({
  kind: z.string(),
  document_count: z.int().nonnegative(),
  total_bytes: z.int().nonnegative(),
})

const storageByStatusSchema = z.object({
  status: z.string(),
  document_count: z.int().nonnegative(),
  total_bytes: z.int().nonnegative(),
})

export const platformSystemOverviewSchema = z.object({
  installation: z.object({
    edition: z.string(),
    installed_release: z.string().nullable(),
    licensed_release: z.string().nullable(),
    lms_enabled: z.boolean(),
    server_time: z.iso.datetime({ offset: true }),
  }),
  storage: z.object({
    total_documents: z.int().nonnegative(),
    total_bytes: z.int().nonnegative(),
    active_documents: z.int().nonnegative(),
    archived_documents: z.int().nonnegative(),
    clean_documents: z.int().nonnegative(),
    pending_documents: z.int().nonnegative(),
    version_count: z.int().nonnegative(),
    version_bytes: z.int().nonnegative(),
    by_kind: z.array(storageByKindSchema),
    by_status: z.array(storageByStatusSchema),
  }),
  entities: z.object({
    profiles: z.int().nonnegative(),
    lecturers: z.int().nonnegative(),
    organisations: z.int().nonnegative(),
    course_templates: z.int().nonnegative(),
    course_runs: z.int().nonnegative(),
    jobs_published: z.int().nonnegative(),
    jobs_filled: z.int().nonnegative(),
    support_tickets_open: z.int().nonnegative(),
  }),
  mail_queue: z.object({
    pending: z.int().nonnegative(),
    failed: z.int().nonnegative(),
  }),
  audit: z.object({
    events_total: z.int().nonnegative(),
    latest_event_at: z.iso.datetime({ offset: true }).nullable(),
  }),
  runtime_guidance: z.object({
    health_live_path: z.string(),
    health_ready_path: z.string(),
    updater_unit: z.string(),
    backup_mode: z.string(),
  }),
})

export type PlatformSystemOverview = z.infer<typeof platformSystemOverviewSchema>

const EDITION_LABELS: Record<string, string> = {
  internal: 'Internes Portal',
  'customer-self-hosted': 'Academy Self-Hosted',
  'customer-managed': 'Academy Managed',
}

export function editionLabel(edition: string): string {
  return EDITION_LABELS[edition] ?? edition
}

export function documentKindLabel(kind: string): string {
  return (documentKinds as Record<string, string>)[kind] ?? kind
}

export function documentStatusLabel(status: string): string {
  return documentStatuses[status] ?? status
}

export function formatBytes(bytes: number): string {
  return formatBytesDe(bytes)
}

export async function readPlatformSystemOverview(
  ctx: AdminContext,
  signal?: AbortSignal,
): Promise<PlatformSystemOverview> {
  if (ctx.academy || !(ctx.roles.includes('admin') || ctx.roles.includes('owner'))) {
    throw new Error('denied')
  }
  const timeout = AbortSignal.timeout(SYSTEM_OVERVIEW_TIMEOUT_MS)
  const combined = signal
    ? AbortSignal.any([ctx.signal, signal, timeout])
    : AbortSignal.any([ctx.signal, timeout])
  const scoped: AdminContext = { ...ctx, signal: combined }
  const raw = await scopedRpc(scoped, 'platform_system_overview')
  const parsed = platformSystemOverviewSchema.parse(raw)
  await assertCurrent(ctx.client, ctx.session)
  combined.throwIfAborted()
  return parsed
}
