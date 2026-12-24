import { z } from 'zod'
import {
  operationalPreset,
  operationalPresetPayload,
  operationalPresetSelection,
  type OperationalPreset,
} from '../../shared/courses/operational-preset-schema'
import { courseSeriesClasses } from '../../shared/courses/course-series-schema'
import { venueSchema } from '../../shared/courses/delivery-schema'
import { courseRpc } from './course-request'
import { fetchPortalQuery, invalidatePortalQueries } from './query-client'
import type { TemplateContext } from './template-library'

export type Preset = OperationalPreset
export type Selection = z.infer<typeof operationalPresetSelection>
export type Adoption = { selection: Selection; zone?: string; delivery?: 'online' | 'onsite'; times: boolean }
export async function readPresets(ctx: TemplateContext, company: string) {
  const orgId = z.uuid().parse(company)
  return fetchPortalQuery(
    { userId: ctx.session.user.id, key: 'presets:' + orgId, ttlMs: 30_000, signal: ctx.signal },
    async (signal) => {
      const rows = z
        .array(operationalPreset)
        .parse(
          await courseRpc({ ...ctx, signal }, 'training_operational_presets', { p_organisation_id: orgId }),
        )
      return rows.filter((r) => !r.archived_at)
    },
  )
}
export async function readClasses(ctx: TemplateContext, company: string) {
  const orgId = z.uuid().parse(company)
  return fetchPortalQuery(
    { userId: ctx.session.user.id, key: 'classes:' + orgId, ttlMs: 30_000, signal: ctx.signal },
    async (signal) =>
      courseSeriesClasses.parse(
        await courseRpc({ ...ctx, signal }, 'course_series_classes', { p_organisation_id: orgId }),
      ),
  )
}
export async function presetVenues(ctx: TemplateContext, company: string) {
  const orgId = z.uuid().parse(company)
  // Keep under the 'venues:' prefix so venue writes invalidate it without colliding with readVenues' active-only list.
  return fetchPortalQuery(
    { userId: ctx.session.user.id, key: 'venues:all:' + orgId, ttlMs: 30_000, signal: ctx.signal },
    async (signal) =>
      z
        .array(venueSchema)
        .parse(await courseRpc({ ...ctx, signal }, 'training_venue_directory', { p_organisation_id: orgId })),
  )
}
export function adopt(
  company: string,
  row: Preset,
  zone: boolean,
  delivery: boolean,
  times: boolean,
): Adoption {
  if (row.archived_at) throw new Error('archived')
  const cfg = row.config
  const apply_delivery = Boolean(delivery && cfg.delivery)
  return {
    selection: operationalPresetSelection.parse({
      id: row.id,
      revision: row.revision,
      organisation_id: company,
      apply_delivery,
      starts_at: cfg.starts_at,
      ends_at: cfg.ends_at,
    }),
    zone: (zone && cfg.time_zone) || undefined,
    delivery: apply_delivery ? (cfg.delivery?.mode === 'onsite' ? 'onsite' : 'online') : undefined,
    times: !!(times && cfg.starts_at && cfg.ends_at),
  }
}
export function adoptTime(input: string, time: string | null) {
  return input && time ? input.slice(0, 10) + 'T' + time : input
}
export function presetForm(row?: Preset) {
  const cfg = row?.config
  return {
    name: row?.name ?? '',
    zone: cfg?.time_zone ?? '',
    start: cfg?.starts_at ?? '',
    end: cfg?.ends_at ?? '',
    contact: cfg?.contact_id ?? '',
    mode: String(cfg?.delivery?.mode ?? ''),
    venue: cfg?.delivery?.venue_id ?? '',
    platform: String(cfg?.delivery?.meeting_platform ?? ''),
    instructions: cfg?.delivery?.teaching_instructions ?? '',
  }
}
export function presetRequest(form: ReturnType<typeof presetForm>) {
  if (!!form.start !== !!form.end || (form.start && form.start >= form.end)) throw new Error('clocks')
  return operationalPresetPayload.parse({
    name: form.name,
    archived: false,
    config: {
      time_zone: form.zone.trim() || null,
      starts_at: form.start || null,
      ends_at: form.end || null,
      contact_id: form.contact || null,
      delivery: form.mode
        ? {
            mode: form.mode,
            venue_id: form.venue || null,
            meeting_platform: form.platform || null,
            teaching_instructions: form.instructions.trim(),
          }
        : null,
    },
  })
}
export async function writePreset(
  ctx: TemplateContext,
  company: string,
  row: Preset | undefined,
  payload: z.infer<typeof operationalPresetPayload>,
) {
  if (row?.archived_at || (!row && payload.archived)) throw new Error('archived')
  const orgId = z.uuid().parse(company)
  const saved = operationalPreset.parse(
    await courseRpc(ctx, 'save_training_operational_preset', {
      p_organisation_id: orgId,
      p_preset_id: row?.id ?? null,
      p_expected_revision: row?.revision ?? 0,
      p_payload: operationalPresetPayload.parse(payload),
    }),
  )
  if (
    (row && saved.id !== row.id) ||
    saved.revision !== (row?.revision ?? 0) + 1 ||
    !!saved.archived_at !== payload.archived
  )
    throw new Error('receipt')
  invalidatePortalQueries('presets:' + orgId)
  return saved
}
