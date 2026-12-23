import { z } from 'zod'
import type { CourseDetail } from './course-library'
import { assertCurrent } from './portal-setup'
import { meetingHref } from './agenda-command'
import { mayPlan, type PlannerContext } from './course-planning'
import { cachedRead, invalidateQueryCache } from './query-cache'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })
const field = z
  .string()
  .max(2000)
  .refine((value) => !value.includes('\0'))
const fields = [
  'name',
  'street',
  'house_number',
  'address_line',
  'postal_code',
  'city',
  'region',
  'country',
  'building',
  'floor',
  'room',
  'time_zone',
  'contact_name',
  'contact_phone',
  'contact_email',
  'reception',
  'access',
  'parking',
  'transport',
  'accessibility',
  'equipment',
  'notes',
] as const
const details = z.partialRecord(z.enum(fields), z.string().max(1000))
const venueSchema = z.object({
  id: uuid,
  revision: z.int().positive(),
  details,
  is_default: z.boolean(),
  archived_at: instant.nullable(),
})
export type CourseVenue = z.infer<typeof venueSchema>
export const modes = { online: 'Online', onsite: 'Vor Ort', hybrid: 'Hybrid' } as const
export const platforms = {
  teams: 'Microsoft Teams',
  zoom: 'Zoom',
  meet: 'Google Meet',
  webex: 'Webex',
  other: 'Andere Plattform',
} as const
const mode = z.enum(['online', 'onsite', 'hybrid'])
const config = z.object({
  mode: mode.optional(),
  venue_id: uuid.nullish(),
  venue: details.nullish(),
  meeting_platform: z.enum(['teams', 'zoom', 'meet', 'webex', 'other', 'company']).nullish(),
  meeting_url: field.nullish(),
  meeting_id: field.nullish(),
  meeting_access: field.nullish(),
  teaching_instructions: field.nullish(),
})
export type DeliveryConfig = z.infer<typeof config>
const viewSchema = z.object({
  organisation_id: uuid.nullable(),
  revision: z.int().nonnegative(),
  can_edit: z.boolean(),
  can_admin_override: z.boolean().optional(),
  overrides_enabled: z.boolean(),
  defaults: config.nullable(),
  sessions: z.array(
    z.object({
      id: uuid,
      starts_at: instant,
      ends_at: instant,
      effective: config.nullable(),
      override: config.nullable(),
    }),
  ),
})
export type DeliveryView = z.infer<typeof viewSchema>
export function canEditDelivery(view: Pick<DeliveryView, 'can_edit' | 'can_admin_override'>) {
  return view.can_edit || Boolean(view.can_admin_override)
}
export function isDeliveryAdminOverride(view: Pick<DeliveryView, 'can_edit' | 'can_admin_override'>) {
  return !view.can_edit && Boolean(view.can_admin_override)
}
export type DeliveryDraft = {
  defaults: DeliveryConfig
  overrides_enabled: boolean
  overrides: Record<string, DeliveryConfig | null>
}
type Run = Pick<CourseDetail, 'id' | 'course_sessions' | 'organisation_id' | 'archived_at'>
export function parseDelivery(data: unknown, run: Run) {
  const view = viewSchema.parse(data)
  const byId = new Map(run.course_sessions.map((slot) => [slot.id, slot]))
  for (const slot of view.sessions) {
    const original = byId.get(slot.id)
    if (
      !original ||
      Date.parse(slot.starts_at) !== Date.parse(original.starts_at) ||
      Date.parse(slot.ends_at) !== Date.parse(original.ends_at)
    )
      throw new Error('changed')
    byId.delete(slot.id)
  }
  if (
    byId.size ||
    (canEditDelivery(view) && (!view.defaults || view.organisation_id !== run.organisation_id))
  )
    throw new Error('changed')
  return view
}
export function locationLabel(location: CourseVenue['details']) {
  return [location.name, location.city, location.room].filter(Boolean).join(' · ')
}
export function deliveryDraft(view: DeliveryView): DeliveryDraft {
  if (!canEditDelivery(view) || !view.defaults?.mode) throw new Error('denied')
  return { defaults: { ...view.defaults }, overrides_enabled: view.overrides_enabled, overrides: {} }
}
const inputConfig = config.omit({ venue: true })
function input(value: DeliveryConfig) {
  const clean = inputConfig.parse(value)
  if (clean.meeting_url && !meetingHref(clean.meeting_url)) throw new Error('invalid_url')
  if (clean.meeting_platform === 'company') throw new Error('denied')
  return clean
}
export function deliveryRequest(run: Run, view: DeliveryView, draft: DeliveryDraft) {
  const current = parseDelivery(view, run)
  if (!canEditDelivery(current) || run.archived_at) throw new Error('denied')
  mode.parse(draft.defaults.mode)
  const patches = Object.entries(draft.overrides)
  if (patches.length > 60 || patches.some(([id]) => !current.sessions.some((slot) => slot.id === id)))
    throw new Error('changed')
  const override = isDeliveryAdminOverride(current)
  return {
    p_course_run_id: uuid.parse(run.id),
    p_expected_revision: current.revision,
    p_payload: {
      defaults: input(draft.defaults),
      overrides_enabled: z.boolean().parse(draft.overrides_enabled),
      overrides: Object.fromEntries(
        patches.map(([key, value]) => [key, value === null ? null : input(value)]),
      ),
    },
    ...(override ? { p_admin_override: true } : {}),
  }
}
type DeliveryRpcName = Extract<
  import('./scoped-rpc').NativeRpcName,
  'training_delivery_view' | 'save_training_delivery' | 'training_venue_directory' | 'save_training_venue'
>
type DeliveryRpcArgs<K extends DeliveryRpcName> = K extends 'save_training_delivery'
  ? import('./scoped-rpc').NativeRpcArgs<K> & { p_admin_override?: boolean }
  : import('./scoped-rpc').NativeRpcArgs<K>
async function rpc<K extends DeliveryRpcName>(ctx: PlannerContext, name: K, args: DeliveryRpcArgs<K>) {
  if (name !== 'training_delivery_view' && name !== 'save_training_delivery' && !mayPlan(ctx.permissions))
    throw new Error('denied')
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc(name, args)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}
export async function readDelivery(ctx: PlannerContext, run: Run) {
  const data = await rpc(ctx, 'training_delivery_view', { p_course_run_id: uuid.parse(run.id) })
  return data === null ? null : parseDelivery(data, run)
}
export async function saveDelivery(ctx: PlannerContext, run: Run, view: DeliveryView, draft: DeliveryDraft) {
  const request = deliveryRequest(run, view, draft)
  const saved = parseDelivery(await rpc(ctx, 'save_training_delivery', request), run)
  if (saved.revision !== view.revision + 1 || saved.organisation_id !== view.organisation_id)
    throw new Error('unconfirmed')
  return saved
}
export async function readVenues(ctx: PlannerContext, view: DeliveryView) {
  if (!canEditDelivery(view) || !view.organisation_id) throw new Error('denied')
  const orgId = uuid.parse(view.organisation_id)
  return cachedRead(
    { userId: ctx.session.user.id, key: 'venues:' + orgId, ttlMs: 30_000, signal: ctx.signal },
    async (signal) => {
      const rows = z
        .array(venueSchema)
        .parse(await rpc({ ...ctx, signal }, 'training_venue_directory', { p_organisation_id: orgId }))
      if (new Set(rows.map((row) => row.id)).size !== rows.length) throw new Error('changed')
      return rows.filter((row) => !row.archived_at)
    },
  )
}
export function venueDraft(zone: string | null) {
  return {
    name: '',
    street: '',
    house_number: '',
    postal_code: '',
    city: '',
    country: '',
    room: '',
    time_zone: zone || Intl.DateTimeFormat().resolvedOptions().timeZone,
  }
}
export type VenueDraft = ReturnType<typeof venueDraft>
export async function createVenue(ctx: PlannerContext, view: DeliveryView, draft: VenueDraft) {
  if (!canEditDelivery(view) || !view.organisation_id) throw new Error('denied')
  const data = details.parse(draft)
  const name = z.string().trim().min(1).max(160)
  const required = {
    name: name.parse(data.name),
    city: name.parse(data.city),
    country: name.max(100).parse(data.country),
  }
  if (!data.time_zone) throw new Error('time_zone')
  try {
    new Intl.DateTimeFormat('de', { timeZone: data.time_zone })
  } catch {
    throw new Error('time_zone')
  }
  const result = await rpc(ctx, 'save_training_venue', {
    p_organisation_id: uuid.parse(view.organisation_id),
    p_venue_id: null,
    p_expected_revision: 0,
    p_payload: { details: { ...data, ...required }, is_default: false, archived: false },
  })
  const id = uuid.safeParse(result).data
  if (!id) throw new Error('unconfirmed')
  invalidateQueryCache('venues:')
  return id
}
export function deliveryError(error: unknown) {
  const code = typeof error === 'object' && error && 'code' in error ? error.code : undefined
  const reason = error instanceof Error ? error.message : ''
  if (reason === 'invalid_url')
    return 'Bitte eine gültige HTTPS-Adresse ohne eingebettete Zugangsdaten eingeben.'
  if (reason === 'time_zone') return 'Bitte eine gültige Zeitzone eingeben, zum Beispiel Europe/Berlin.'
  if (reason === 'changed' || code === 'PT409' || code === '40001')
    return 'Der Kurs wurde inzwischen geändert oder gesperrt. Bitte die Kursdaten neu laden.'
  if (reason === 'session_changed' || code === 'PT401')
    return 'Die Anmeldung hat sich geändert. Bitte erneut anmelden.'
  if (reason === 'denied' || code === '42501' || code === 'PT403')
    return 'Keine Berechtigung für diese Änderung.'
  if (code === '22023' || code === 'PT400' || error instanceof z.ZodError)
    return 'Bitte Pflichtfelder, Veranstaltungsort und Online-Zugang für alle Termine prüfen.'
  return 'Keine Bestätigung erhalten. Bitte den aktuellen Stand neu laden.'
}
