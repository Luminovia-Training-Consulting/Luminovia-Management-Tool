import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, it, expect, vi } from 'vitest'
import {
  parseDelivery,
  deliveryDraft,
  deliveryRequest,
  saveDelivery,
  readDelivery,
  createVenue,
  readVenues,
  venueDraft,
} from '../app/lib/course-delivery'
const id = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const org = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const key = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const slot = { id: key, starts_at: '2031-02-11T09:00:00Z', ends_at: '2031-02-11T11:00:00Z' }
const run = { id, organisation_id: org, archived_at: null, course_sessions: [slot] }
const location = { name: 'Zentrale', city: 'Berlin', country: 'DE', time_zone: 'Europe/Berlin' }
const view = parseDelivery(
  {
    revision: 2,
    organisation_id: org,
    can_edit: true,
    overrides_enabled: true,
    defaults: {
      mode: 'hybrid',
      venue: location,
      venue_id: key,
      meeting_platform: 'teams',
      meeting_url: 'https://example.invalid/meet',
    },
    sessions: [{ ...slot, effective: { mode: 'online' }, override: { mode: 'online' } }],
  },
  run,
)
function fixture() {
  const session = { access_token: 'local-fixture', user: { id: key } } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const abortSignal = vi.fn().mockResolvedValue({ data: view })
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  const ctx = { client, session, permissions: ['courses.manage'], signal: new AbortController().signal }
  return { ctx, rpc, getSession, abortSignal }
}
describe('structured delivery setup', () => {
  it('pins the revision, strips venue snapshots and patches only changed sessions', () => {
    const draft = deliveryDraft(view)
    draft.overrides_enabled = false
    const args = deliveryRequest(run, view, draft)
    expect(args).toEqual({
      p_course_run_id: id,
      p_expected_revision: 2,
      p_payload: {
        defaults: {
          mode: 'hybrid',
          venue_id: key,
          meeting_platform: 'teams',
          meeting_url: 'https://example.invalid/meet',
        },
        overrides_enabled: false,
        overrides: {},
      },
    })
    draft.overrides[key] = { venue_id: null, meeting_url: 'https://example.invalid/lesson' }
    expect(deliveryRequest(run, view, draft).p_payload.overrides[key]).toEqual(draft.overrides[key])
    draft.overrides[key] = null
    expect(deliveryRequest(run, view, draft).p_payload.overrides[key]).toBeNull()
  })
  it('rejects different companies, edited sessions, unrelated overrides, archived or locked runs', () => {
    const draft = deliveryDraft(view)
    expect(() => parseDelivery({ ...view, organisation_id: key }, run)).toThrow('changed')
    expect(() => parseDelivery({ ...view, sessions: [] }, run)).toThrow('changed')
    expect(() =>
      parseDelivery(view, { ...run, course_sessions: [{ ...slot, ends_at: '2031-02-11T12:00:00Z' }] }),
    ).toThrow('changed')
    expect(() => deliveryRequest(run, view, { ...draft, overrides: { [org]: null } })).toThrow('changed')
    expect(() => deliveryRequest({ ...run, archived_at: slot.ends_at }, view, draft)).toThrow('denied')
    expect(() => deliveryRequest(run, { ...view, can_edit: false }, draft)).toThrow('denied')
  })
  it('validates HTTPS links for both defaults and session overrides', () => {
    const draft = deliveryDraft(view)
    for (const meeting_url of [
      'http://example.invalid',
      'https://user@example.invalid',
      'javascript:alert(1)',
      'https://example.invalid:0/',
    ]) {
      expect(() =>
        deliveryRequest(run, view, { ...draft, defaults: { mode: 'online', meeting_url } }),
      ).toThrow('invalid_url')
      expect(() => deliveryRequest(run, view, { ...draft, overrides: { [key]: { meeting_url } } })).toThrow(
        'invalid_url',
      )
    }
  })
  it('requires active permissions and the same session, and accepts only the expected new revision', async () => {
    const { ctx, rpc, getSession, abortSignal } = fixture()
    const draft = deliveryDraft(view)
    await expect(readVenues({ ...ctx, permissions: [] }, view)).rejects.toThrow('denied')
    await expect(
      saveDelivery({ ...ctx, permissions: [] }, run, { ...view, can_edit: false }, draft),
    ).rejects.toThrow('denied')
    getSession.mockResolvedValue({ data: { session: null } })
    await expect(saveDelivery(ctx, run, view, draft)).rejects.toThrow('session_changed')
    expect(rpc).not.toHaveBeenCalled()
    getSession.mockResolvedValue({ data: { session: ctx.session } })
    await expect(saveDelivery({ ...ctx, permissions: [] }, run, view, draft)).rejects.toThrow('unconfirmed')
    await expect(saveDelivery(ctx, run, view, draft)).rejects.toThrow('unconfirmed')
    abortSignal.mockResolvedValueOnce({ data: { ...view, revision: 3 } })
    expect((await saveDelivery(ctx, run, view, draft)).revision).toBe(3)
    expect(rpc).toHaveBeenLastCalledWith('save_training_delivery', deliveryRequest(run, view, draft))
    abortSignal.mockResolvedValueOnce({ data: null })
    expect(await readDelivery({ ...ctx, permissions: [] }, run)).toBeNull()
  })
  it('creates only a scoped nondefault venue and filters archived entries', async () => {
    const { ctx, rpc, abortSignal } = fixture()
    const draft = { ...venueDraft(null), ...location }
    await expect(createVenue(ctx, view, { ...draft, time_zone: 'Bad/Zone' })).rejects.toThrow('time_zone')
    expect(rpc).not.toHaveBeenCalled()
    abortSignal.mockResolvedValueOnce({ data: key })
    expect(await createVenue(ctx, view, draft)).toBe(key)
    expect(rpc).toHaveBeenLastCalledWith('save_training_venue', {
      p_organisation_id: org,
      p_venue_id: null,
      p_expected_revision: 0,
      p_payload: { details: draft, is_default: false, archived: false },
    })
    const item = { id: key, revision: 1, details: location, is_default: false, archived_at: null }
    abortSignal.mockResolvedValueOnce({ data: [item, { ...item, id: org, archived_at: slot.starts_at }] })
    expect(await readVenues(ctx, view)).toEqual([item])
  })
  it('supports admin override only when can_edit is false and can_admin_override is true', () => {
    const overrideView = parseDelivery({ ...view, can_edit: false, can_admin_override: true }, run)
    const draft = deliveryDraft(overrideView)
    expect(deliveryRequest(run, overrideView, draft)).toMatchObject({ p_admin_override: true })
    const normalDraft = deliveryDraft(view)
    expect(deliveryRequest(run, view, normalDraft)).not.toHaveProperty('p_admin_override')
  })
})
