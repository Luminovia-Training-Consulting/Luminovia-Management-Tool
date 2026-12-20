import { z } from 'zod'
import type { SupabaseClient } from '@supabase/supabase-js'
const instant = z.iso.datetime({ offset: true })
const slot = z.object({ id: z.uuid(), starts_at: instant, ends_at: instant })
const shapes = {
  personal: slot.extend({ user_id: z.uuid(), title: z.string(), description: z.string() }),
  assignments: slot.extend({ job_claims: z.object({ job_id: z.uuid() }) }),
}
export interface Appointment {
  id: string
  start: string
  end: string
  title: string
  description: string
  job?: string
}
export function localDay(date: Date, offset = 0) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + offset)
}
export async function windowRows(
  client: SupabaseClient,
  actor: string,
  kind: keyof typeof shapes,
  from: Date,
  to: Date,
  signal: AbortSignal,
) {
  const page = z.object({ items: z.array(shapes[kind]).max(250), has_more: z.boolean() })
  const result: Appointment[] = []
  const seen = new Set<string>()
  while (true) {
    signal.throwIfAborted()
    const previous = result.at(-1)
    const { data, error } = await client
      .rpc('personal_calendar_window', {
        p_actor: actor,
        p_kind: kind,
        p_from: from.toISOString(),
        p_to: to.toISOString(),
        p_after_at: previous?.start,
        p_after_id: previous?.id,
      })
      .abortSignal(signal)
    signal.throwIfAborted()
    if (error) throw error
    const { items, has_more } = page.parse(data)
    if (!items.length && has_more) throw new Error('Empty calendar cursor')
    for (const item of items) {
      if (seen.has(item.id) || ('user_id' in item && item.user_id !== actor))
        throw new Error('Inconsistent calendar window')
      seen.add(item.id)
      result.push({
        id: item.id,
        start: item.starts_at,
        end: item.ends_at,
        ...('title' in item
          ? { title: item.title, description: item.description }
          : { title: 'Bestätigter Auftrag', job: item.job_claims.job_id, description: '' }),
      })
    }
    if (!has_more) return result
  }
}
