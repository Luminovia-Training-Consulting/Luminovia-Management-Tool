import { z } from 'zod'
import { parseIsoOffsetEpochMs, validZone } from '../../shared/courses/instants'
import { getDateTimeFormatter } from './format-cache'
import type { ScopedRpc } from './scoped-rpc'
import type { Allocation } from './orders'
import type { Retry } from './job-management'
export function teachingDays(assignment: Allocation, zone: string, now = Date.now()) {
  const days = new Map<string, { date: string; label: string; session: string }>()
  if (!validZone(zone)) return []
  const dateFmt = getDateTimeFormatter('en-US', {
    timeZone: zone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  })
  const labelFmt = getDateTimeFormatter('de', {
    timeZone: zone,
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  })
  for (const slot of assignment.assignment_sessions) {
    if (slot.claim_id !== assignment.id || slot.released_at) continue
    const ms =
      parseIsoOffsetEpochMs(slot.starts_at) ??
      (/[zZ]|[+-]\d{2}:\d{2}$/.test(slot.starts_at) ? Number.NaN : Date.parse(slot.starts_at))
    if (!Number.isFinite(ms) || ms <= now) continue
    const parts = dateFmt.formatToParts(ms)
    let year = ''
    let month = ''
    let day = ''
    for (const part of parts) {
      if (part.type === 'year') year = part.value
      else if (part.type === 'month') month = part.value
      else if (part.type === 'day') day = part.value
    }
    const date = `${year}-${month}-${day}`
    if (date && !days.has(date))
      days.set(date, {
        date,
        label: labelFmt.format(ms),
        session: slot.id,
      })
  }
  return [...days.values()].sort((a, b) => a.date.localeCompare(b.date))
}
const receipt = z.object({
  job_id: z.uuid(),
  released_sessions: z.number().int().positive(),
  teaching_date: z.iso.date(),
})
export async function reportIllness(
  rpc: ScopedRpc,
  assignment: Allocation,
  zone: string,
  day: string,
  key: Retry,
) {
  const entry = teachingDays(assignment, zone).find((item) => item.date === day)
  if (!entry || assignment.status !== 'confirmed') throw new Error('missing_session')
  const args = { p_claim_id: assignment.id, p_session_id: entry.session }
  const result = receipt.parse(await rpc('report_assignment_sick_day', { ...args, p_request_id: key(args) }))
  if (result.teaching_date !== day) throw new Error('conflict')
  return result
}
