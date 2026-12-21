import { z } from 'zod'
import { zonedInstant } from '../../shared/courses/dates'
import {
  briefingValuesSchema,
  briefingValues,
  briefingWebUrl,
  responseSchema,
  type JobBriefingData,
  type BriefingValues,
} from '../../shared/jobs/briefing'
import {
  personSchema,
  planSchema,
  audienceSchema,
  type Action,
  type Person,
} from '../../shared/jobs/publication'
import {
  jobFiltersSchema,
  savedViewsSchema,
  savedViewSchema,
  type SavedJobView,
} from '../../shared/jobs/discovery-schema'
import type { ScopedRpc } from './scoped-rpc'
import { requestKey, type Attempt } from './request-key'
import type { JobDetail } from './jobs'
export {
  briefingValues,
  briefingWebUrl,
  type BriefingValues,
  type JobBriefingData,
  type Action,
  type Person,
  type SavedJobView,
}
export type Publication = z.infer<typeof planSchema>
export function retries() {
  let previous: Attempt | undefined
  return (payload: unknown) => {
    previous = requestKey(payload, previous)
    return previous.key
  }
}
export type Retry = ReturnType<typeof retries>
const denied = (): never => {
  throw Object.assign(new Error('job_denied'), { code: '42501' })
}
type BriefingJob = Pick<JobDetail, 'dispatch_only' | 'id' | 'status'>
export function readBriefingRecord(raw: unknown) {
  const item = responseSchema.parse(raw)
  if (
    !item.contact_visible &&
    (item.contact_description || item.contact_email || item.contact_name || item.contact_phone)
  )
    return denied()
  if (item.has_contact) item.fallback_contact = null
  return item
}
export async function readBriefing(request: ScopedRpc, job: BriefingJob) {
  if (job.dispatch_only) return denied()
  return readBriefingRecord(await request('job_briefing', { p_job_id: job.id }))
}
export function displayedContact(item: JobBriefingData) {
  if (!item.has_contact) return item.fallback_contact ? { ...item.fallback_contact, description: '' } : null
  return item.contact_visible
    ? {
        name: item.contact_name,
        email: item.contact_email,
        phone: item.contact_phone,
        description: item.contact_description,
      }
    : null
}
export async function saveBriefing(
  request: ScopedRpc,
  job: BriefingJob,
  source: JobBriefingData,
  values: BriefingValues,
  key: Retry,
) {
  if (job.dispatch_only || job.status === 'archived' || !source.can_manage || !source.can_edit)
    return denied()
  const payload = briefingValuesSchema.parse(values)
  if (payload.reference_url) payload.reference_url = briefingWebUrl(payload.reference_url)!
  const args = { p_job_id: job.id, p_expected_version: source.version, p_payload: payload }
  const result = readBriefingRecord(await request('save_job_briefing', { ...args, p_request_id: key(args) }))
  if (result.version <= source.version) throw new Error('conflict')
  return result
}
export const audiences = {
  marketplace: 'Alle Berechtigten',
  selected: 'Nur ausgewählte Personen',
  priority: 'Auswahl mit Vorrang',
}
export const publicationLabels = {
  scheduled: 'Geplant',
  active: 'Aktiv',
  released: 'Freigegeben',
  expired: 'Abgelaufen',
  cancelled: 'Zurückgezogen',
  blocked: 'Blockiert',
  accepted: 'Angenommen',
  available: 'Verfügbar',
}
export async function publication(request: ScopedRpc, job: string) {
  const args = { p_job_id: job }
  const lifecycle = z.object({ can_manage: z.literal(true) }).safeParse(await request('job_lifecycle', args))
  if (!lifecycle.success) return denied()
  return planSchema.parse(await request('job_publication_plan', args))
}
export async function publicationPeople(request: ScopedRpc, job: string, search: string) {
  return z.array(personSchema).parse(
    await request('job_publication_candidates', {
      p_job_id: job,
      p_search: z.string().trim().max(120).parse(search),
    }),
  )
}
export function preparePublication(
  plan: Publication,
  value: string,
  opens: string,
  until: string,
  people: Person[],
): Action {
  const audience = audienceSchema.parse(value)
  const restricted = audience !== 'marketplace'
  const starts = opens ? zonedInstant(opens, plan.time_zone) : null
  const ends = restricted ? zonedInstant(until, plan.time_zone) : null
  const ids = restricted
    ? z
        .array(personSchema)
        .min(1)
        .max(40)
        .parse(people)
        .map((p) => p.id)
    : []
  if (
    (opens && !starts) ||
    (restricted && !ends) ||
    (ends && Date.parse(ends) <= (starts ? Date.parse(starts) : Date.now())) ||
    new Set(ids).size !== ids.length
  )
    throw new Error('invalid_schedule')
  return {
    kind: 'schedule',
    payload: { audience, opens_at: starts, selection_ends_at: ends, lecturer_ids: ids },
  }
}
export async function applyPublication(
  request: ScopedRpc,
  job: string,
  source: Publication,
  value: Action,
  key: Retry,
) {
  switch (value.kind) {
    case 'cancel_invitation':
      if (
        !source.invitees.some(
          (p) => p.id === value.payload.lecturer_id && ['available', 'scheduled'].includes(p.status),
        )
      )
        return denied()
      break
    case 'cancel':
      if (source.state !== 'scheduled' && !(source.state === 'active' && source.can_schedule)) return denied()
      break
    case 'schedule':
      if (!source.can_schedule || source.state === 'scheduled' || source.state === 'active') return denied()
      break
  }
  const args = {
    p_job_id: job,
    p_expected_version: source.version,
    p_action: value.kind,
    p_payload: value.payload,
  }
  return planSchema.parse(await request('job_publication_action', { ...args, p_request_id: key(args) }))
}
export const views = async (request: ScopedRpc) =>
  savedViewsSchema.parse(await request('saved_job_views', {}))
export async function saveView(
  request: ScopedRpc,
  previous: SavedJobView | undefined,
  name: string,
  filters: unknown,
  key: Retry,
) {
  const args = {
    p_name: z.string().trim().min(1).max(80).parse(name),
    p_expected_version: previous?.version ?? 0,
    p_filters: jobFiltersSchema.parse(filters),
  }
  const p_id = previous?.id ?? key(args)
  const result = savedViewSchema.parse(await request('save_job_view', { ...args, p_id }))
  if (result.id !== p_id || result.version <= args.p_expected_version) throw new Error('conflict')
  return result
}
export const removeView = async (request: ScopedRpc, view: SavedJobView) =>
  request('remove_job_view', { p_id: view.id, p_expected_version: view.version })
