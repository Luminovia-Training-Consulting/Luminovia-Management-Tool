import { z } from 'zod'
import type { JsonValue } from '../../shared/generated/rust/json-value'
import { localMinute } from './agenda-command'
import type { SlotDraft } from './course-planning'
import type { ScopedRpc } from './scoped-rpc'
import type { CourseTemplate } from './template-library'

export const trainingBlockListItemSchema = z.object({
  job_id: z.uuid(),
  code: z.string().nullable().optional(),
  department: z.string().nullable().optional(),
  status: z.string(),
  provisional: z.boolean(),
  external_id: z.string().optional(),
  title: z.string().optional(),
  session_count: z.number().int().nonnegative(),
  scheduled_minutes: z.number().nonnegative(),
  starts_at: z.string().nullable().optional(),
  ends_at: z.string().nullable().optional(),
})
export type TrainingBlockListItem = z.infer<typeof trainingBlockListItemSchema>

export const trainingBlockSessionSchema = z.object({
  starts_at: z.string(),
  ends_at: z.string(),
})
export type TrainingBlockSession = z.infer<typeof trainingBlockSessionSchema>

export const trainingBlockReviewDetailSchema = z.object({
  job_id: z.uuid(),
  code: z.string().nullable().optional(),
  department: z.string().nullable().optional(),
  status: z.string(),
  provisional: z.boolean(),
  title: z.string().nullable().optional(),
  description: z.string().nullable().optional(),
  terms: z.string().nullable().optional(),
  currency: z.string().nullable().optional(),
  rate_unit: z.string().nullable().optional(),
  delivery_type: z.enum(['online', 'onsite']).nullable().optional(),
  location: z.string().nullable().optional(),
  version: z.number().int(),
  response: z.string(),
  scheduled_minutes: z.number().nonnegative(),
  sessions: z.array(trainingBlockSessionSchema),
  eligibility: z.string(),
  management: z.boolean(),
  publication_ready: z.boolean().optional(),
  external_id: z.string().optional(),
  source_version: z.string().optional(),
  module_key: z.string().optional(),
  review_flags: z.array(z.string()).optional(),
  lecturer_fee_cents: z.number().nullable().optional(),
  customer_fee_cents: z.number().nullable().optional(),
})
export type TrainingBlockReviewDetail = z.infer<typeof trainingBlockReviewDetailSchema>

export const trainingBlockImportBlockPreviewSchema = z.object({
  external_id: z.string(),
  job_id: z.string().nullable().optional(),
  decision: z.string(),
  candidate_count: z.number().int().nonnegative(),
  review_warning: z.string().nullable().optional(),
  session_count: z.number().int().nonnegative(),
  provisional: z.boolean(),
  changed_fields: z.array(z.string()).default([]),
})
export type TrainingBlockImportBlockPreview = z.infer<typeof trainingBlockImportBlockPreviewSchema>

export const trainingBlockImportPreviewSchema = z.object({
  review_token: z.string().regex(/^[a-f0-9]{64}$/),
  blocks: z.array(trainingBlockImportBlockPreviewSchema),
  internal_rows: z.number().int().nonnegative(),
  internal_changes: z.array(
    z.object({
      external_id: z.string(),
      decision: z.string(),
    }),
  ),
  imported: z.number().int().nonnegative().optional(),
})
export type TrainingBlockImportPreview = z.infer<typeof trainingBlockImportPreviewSchema>

export const trainingBlockPackageSummarySchema = z.object({
  schema_version: z.literal(2),
  source_key: z.string().min(1).max(80),
  source_version: z.string().min(1).max(120),
  jobs: z.array(z.record(z.string(), z.unknown())).min(1).max(250),
  internal_schedule: z.array(z.record(z.string(), z.unknown())).max(500).optional(),
})

export interface PlannerBlockInsertPayload {
  source: 'template' | 'block_review'
  templateId?: string
  jobId?: string
  title?: string
  delivery?: 'online' | 'onsite'
  venue?: string
  slots: SlotDraft[]
  mode: 'replace' | 'append'
}

export interface PlannerBlockImporterHandlers {
  loadImports?: (organisationId: string) => Promise<TrainingBlockListItem[]>
  loadDetail?: (jobId: string) => Promise<TrainingBlockReviewDetail | null>
  previewPackage?: (organisationId: string, pkg: JsonValue) => Promise<TrainingBlockImportPreview>
  importPackage?: (
    organisationId: string,
    pkg: JsonValue,
    reviewToken: string,
  ) => Promise<TrainingBlockImportPreview>
}

export function createPlannerBlockHandlers(rpcFactory: () => ScopedRpc): PlannerBlockImporterHandlers {
  return {
    loadImports: (orgId) => listTrainingBlockImports(rpcFactory(), orgId),
    loadDetail: (jobId) => readTrainingBlockReview(rpcFactory(), jobId),
    previewPackage: (orgId, pkg) => previewTrainingBlockImport(rpcFactory(), orgId, pkg),
    importPackage: (orgId, pkg, reviewToken) => importTrainingBlocks(rpcFactory(), orgId, pkg, reviewToken),
  }
}

export const blockDecisionLabels: Record<string, string> = {
  new: 'Neu',
  unchanged: 'Unverändert',
  changed: 'Geändert',
  review_existing: 'Prüfung nötig',
}

export const blockWarningLabels: Record<string, string> = {
  existing_title_and_sessions: 'Gleicher Titel und identische Termine bereits vorhanden',
  parallel_candidates: 'Parallele Einträge mit identischen Terminen gefunden',
}

export const blockStatusLabels: Record<string, string> = {
  draft: 'Entwurf',
  published: 'Veröffentlicht',
  assigned: 'Besetzt',
  cancelled: 'Abgesagt',
  completed: 'Abgeschlossen',
}

/** Reads a single training block review detail via `training_block_review` (in `rpc-map.ts`). */
export async function readTrainingBlockReview(
  rpc: ScopedRpc,
  jobId: string,
): Promise<TrainingBlockReviewDetail | null> {
  const id = z.uuid().parse(jobId.trim())
  const data = await rpc('training_block_review', { p_job_id: id })
  if (data === null) return null
  return trainingBlockReviewDetailSchema.parse(data)
}

/** Lists imported training blocks for an organisation via `list_training_block_imports`. */
export async function listTrainingBlockImports(
  rpc: ScopedRpc,
  organisationId: string,
): Promise<TrainingBlockListItem[]> {
  const orgId = z.uuid().parse(organisationId.trim())
  const data = await rpc('list_training_block_imports', { p_organisation_id: orgId })
  return z.array(trainingBlockListItemSchema).parse(data)
}

/** Lists block offer summaries for up to 100 job IDs via `list_training_block_offers`. */
export async function listTrainingBlockOffers(
  rpc: ScopedRpc,
  jobIds: readonly string[],
): Promise<TrainingBlockListItem[]> {
  const ids = z.array(z.uuid()).max(100).parse(jobIds)
  if (!ids.length) return []
  const data = await rpc('list_training_block_offers', { p_job_ids: ids })
  return z.array(trainingBlockListItemSchema).parse(data)
}

/** Previews a schema_version 2 training block package via `preview_training_block_import`. */
export async function previewTrainingBlockImport(
  rpc: ScopedRpc,
  organisationId: string,
  pkg: JsonValue,
): Promise<TrainingBlockImportPreview> {
  const orgId = z.uuid().parse(organisationId.trim())
  const data = await rpc('preview_training_block_import', {
    p_organisation_id: orgId,
    p_package: pkg,
  })
  return trainingBlockImportPreviewSchema.parse(data)
}

/** Commits a reviewed schema_version 2 training block package via `import_training_blocks`. */
export async function importTrainingBlocks(
  rpc: ScopedRpc,
  organisationId: string,
  pkg: JsonValue,
  reviewToken: string,
): Promise<TrainingBlockImportPreview> {
  const orgId = z.uuid().parse(organisationId.trim())
  const token = z
    .string()
    .regex(/^[a-f0-9]{64}$/)
    .parse(reviewToken.trim())
  const data = await rpc('import_training_blocks', {
    p_organisation_id: orgId,
    p_package: pkg,
    p_review_token: token,
  })
  return trainingBlockImportPreviewSchema.parse(data)
}

export function validateBlockImportPackageJson(raw: string): JsonValue {
  const trimmed = raw.trim()
  if (!trimmed) throw new Error('Bitte ein JSON-Paket (schema_version 2) einfügen.')
  if (trimmed.length > 2_000_000) throw new Error('Das Paket überschreitet das Limit von 2 MB.')
  let parsed: unknown
  try {
    parsed = JSON.parse(trimmed)
  } catch {
    throw new Error('Ungültiges JSON-Format. Bitte Syntax prüfen.')
  }
  const summary = trainingBlockPackageSummarySchema.safeParse(parsed)
  if (!summary.success) {
    throw new Error(
      'Paket entspricht nicht schema_version 2 (erforderlich: source_key, source_version, 1–250 jobs).',
    )
  }
  return parsed as JsonValue
}

function formatInstantInZone(iso: string, timeZone?: string): string {
  const ms = Date.parse(iso)
  if (!Number.isFinite(ms)) return ''
  if (!timeZone) return localMinute(new Date(ms))
  try {
    const formatter = new Intl.DateTimeFormat('en-US', {
      timeZone,
      calendar: 'iso8601',
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    })
    let year = ''
    let month = ''
    let day = ''
    let hour = ''
    let minute = ''
    for (const part of formatter.formatToParts(ms)) {
      if (part.type === 'year') year = part.value
      else if (part.type === 'month') month = part.value
      else if (part.type === 'day') day = part.value
      else if (part.type === 'hour') hour = part.value === '24' ? '00' : part.value
      else if (part.type === 'minute') minute = part.value
    }
    if (year && month && day && hour && minute) {
      return `${year}-${month}-${day}T${hour}:${minute}`
    }
  } catch {
    // Fall back to device local time if timeZone is invalid.
  }
  return localMinute(new Date(ms))
}

export function sessionsToSlotDrafts(
  sessions: readonly TrainingBlockSession[],
  timeZone?: string,
): SlotDraft[] {
  return sessions
    .map((slot) => ({
      start: formatInstantInZone(slot.starts_at, timeZone),
      end: formatInstantInZone(slot.ends_at, timeZone),
    }))
    .filter((slot) => Boolean(slot.start && slot.end))
    .sort((a, b) => a.start.localeCompare(b.start) || a.end.localeCompare(b.end))
}

export function mergeSlotDrafts(
  existing: readonly SlotDraft[],
  incoming: readonly SlotDraft[],
  mode: 'replace' | 'append',
): SlotDraft[] {
  if (!incoming.length) return [...existing]
  if (mode === 'replace') return incoming.map((slot) => ({ ...slot }))
  const kept = existing.filter((slot) => slot.start.trim() || slot.end.trim())
  return [...kept, ...incoming.map((slot) => ({ ...slot }))].sort(
    (a, b) => a.start.localeCompare(b.start) || a.end.localeCompare(b.end),
  )
}

export function filterReusableTemplates(
  templates: readonly CourseTemplate[],
  query: string,
  importedOnly: boolean,
): CourseTemplate[] {
  const needle = query.trim().toLocaleLowerCase('de')
  return templates.filter((tpl) => {
    if (tpl.archived_at) return false
    if (importedOnly && !tpl.building_block_id) return false
    if (!needle) return true
    const haystack = [tpl.title, tpl.description, tpl.syllabus, tpl.prerequisites]
      .filter(Boolean)
      .join(' ')
      .toLocaleLowerCase('de')
    return haystack.includes(needle)
  })
}

export function filterTrainingBlockImports(
  items: readonly TrainingBlockListItem[],
  query: string,
): TrainingBlockListItem[] {
  const needle = query.trim().toLocaleLowerCase('de')
  if (!needle) return [...items]
  return items.filter((item) => {
    const haystack = [item.title, item.code, item.external_id, item.department, item.status]
      .filter(Boolean)
      .join(' ')
      .toLocaleLowerCase('de')
    return haystack.includes(needle)
  })
}

export function formatBlockDuration(minutes: number): string {
  if (!Number.isFinite(minutes) || minutes <= 0) return '—'
  const rounded = Math.round(minutes)
  const hours = Math.floor(rounded / 60)
  const rest = rounded % 60
  if (!hours) return `${rest} Min.`
  return rest ? `${hours} Std. ${rest} Min.` : `${hours} Std.`
}

export function plannerBlockErrorMessage(reason: unknown): string {
  if (typeof reason === 'object' && reason !== null && 'code' in reason) {
    const code = String(reason.code)
    if (code === '42501' || code === 'PT401' || code === 'PT403') {
      return 'Keine Berechtigung zum Laden oder Importieren von Trainingsbausteinen.'
    }
    if (code === '409' || code === 'PT409') {
      return 'Das Paket oder die Daten wurden zwischenzeitlich geändert. Bitte erneut prüfen.'
    }
    if (code === '400' || code === '22023') {
      return 'Anfrage abgelehnt. Bitte Paketstruktur, Organisation und Job-ID prüfen.'
    }
  }
  if (reason instanceof Error && reason.message && !/^[a-z_]+$/.test(reason.message)) {
    return reason.message
  }
  return 'Trainingsbaustein konnte nicht geladen werden.'
}
