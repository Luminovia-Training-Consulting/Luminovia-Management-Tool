import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  availabilityEntrySchema,
  readMyAvailability,
  readSharedAvailability,
  removeAvailability,
  saveAvailability,
  sharedAvailabilityEntrySchema,
  summarizeAvailability,
} from '../app/lib/availability'
import { clearPortalQueries } from '../app/lib/query-client'

const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const entryId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const fromIso = '2026-05-01T00:00:00.000Z'
const toIso = '2026-05-31T23:59:59.000Z'

const sampleEntry = {
  id: entryId,
  user_id: actor,
  kind: 'available' as const,
  starts_at: '2026-05-04T07:00:00Z',
  ends_at: '2026-05-04T15:00:00Z',
  time_zone: 'Europe/Berlin',
  notes: 'Präsenztag',
  share_with_management: true,
  version: 2,
  created_at: '2026-05-01T08:00:00Z',
  updated_at: '2026-05-02T08:00:00Z',
}

function makeFixture(data: unknown) {
  const session = { user: { id: actor }, access_token: 'fixture-token' } as Session
  const rpc = vi.fn().mockReturnValue({
    setHeader: () => ({
      abortSignal: async () => ({ data, error: null, status: 200 }),
    }),
  })
  const ctx = {
    client: {
      auth: { getSession: async () => ({ data: { session } }) },
      rpc,
    } as unknown as SupabaseClient,
    session,
    signal: new AbortController().signal,
  }
  return { ctx, rpc }
}

beforeEach(() => {
  clearPortalQueries()
})

describe('availability schemas', () => {
  it('parses personal and shared availability entries strictly', () => {
    expect(availabilityEntrySchema.parse(sampleEntry)).toEqual(sampleEntry)
    expect(() => availabilityEntrySchema.parse({ ...sampleEntry, version: -1 })).toThrow()
    expect(() => availabilityEntrySchema.parse({ ...sampleEntry, kind: 'tentative' })).toThrow()

    const shared = {
      id: entryId,
      user_id: actor,
      display_name: 'Ada Lovelace',
      kind: 'unavailable' as const,
      starts_at: '2026-05-05T08:00:00Z',
      ends_at: '2026-05-05T10:30:00Z',
      time_zone: 'Europe/Berlin',
    }
    expect(sharedAvailabilityEntrySchema.parse(shared)).toEqual(shared)
    expect(() => sharedAvailabilityEntrySchema.parse({ ...shared, id: 'not-a-uuid' })).toThrow()
  })
})

describe('summarizeAvailability', () => {
  it('counts entries, rounds summed hours to 1 decimal, and clamps negative durations to 0', () => {
    const summary = summarizeAvailability([
      { kind: 'available', starts_at: '2026-05-04T08:00:00Z', ends_at: '2026-05-04T08:15:00Z' },
      { kind: 'available', starts_at: '2026-05-04T09:00:00Z', ends_at: '2026-05-04T09:15:00Z' },
      { kind: 'available', starts_at: '2026-05-04T12:00:00Z', ends_at: '2026-05-04T10:00:00Z' },
      { kind: 'unavailable', starts_at: '2026-05-05T08:00:00Z', ends_at: '2026-05-05T09:20:00Z' },
      { kind: 'unavailable', starts_at: '2026-05-06T12:00:00Z', ends_at: '2026-05-06T11:00:00Z' },
    ])
    expect(summary).toEqual({
      availableCount: 3,
      unavailableCount: 2,
      availableHours: 0.5,
      unavailableHours: 1.3,
    })
  })
})

describe('readMyAvailability & readSharedAvailability', () => {
  it('caches personal availability reads and supports forced refresh', async () => {
    const { ctx, rpc } = makeFixture([sampleEntry])
    const first = await readMyAvailability(ctx, fromIso, toIso)
    const second = await readMyAvailability(ctx, fromIso, toIso)
    expect(first).toEqual([sampleEntry])
    expect(second).toEqual([sampleEntry])
    expect(rpc).toHaveBeenCalledTimes(1)
    expect(rpc).toHaveBeenCalledWith('my_availability', { p_from: fromIso, p_to: toIso })

    await readMyAvailability(ctx, fromIso, toIso, true)
    expect(rpc).toHaveBeenCalledTimes(2)
  })

  it('rejects shared availability windows longer than 93 days or inverted bounds', async () => {
    const { ctx, rpc } = makeFixture([])
    await expect(
      readSharedAvailability(ctx, '2026-01-01T00:00:00.000Z', '2026-04-05T00:00:00.000Z'),
    ).rejects.toThrow('invalid_window')
    await expect(readSharedAvailability(ctx, toIso, fromIso)).rejects.toThrow('invalid_window')
    expect(rpc).not.toHaveBeenCalled()

    await readSharedAvailability(ctx, fromIso, toIso)
    expect(rpc).toHaveBeenCalledWith('shared_availability', { p_from: fromIso, p_to: toIso })
  })
})

describe('saveAvailability & removeAvailability', () => {
  it('generates a UUID with version 0 for new entries and invalidates availability cache', async () => {
    const generated = '11111111-2222-4333-8444-555555555555'
    vi.spyOn(crypto, 'randomUUID').mockReturnValue(generated)
    const { ctx, rpc } = makeFixture([sampleEntry])
    await readMyAvailability(ctx, fromIso, toIso)
    expect(rpc).toHaveBeenCalledTimes(1)

    rpc.mockReturnValueOnce({
      setHeader: () => ({
        abortSignal: async () => ({ data: generated, error: null, status: 200 }),
      }),
    })
    const savedId = await saveAvailability(ctx, {
      id: '',
      version: 9,
      kind: 'available',
      starts_at: '2026-05-04T09:00:00.000+02:00',
      ends_at: '2026-05-04T17:00:00.000+02:00',
      time_zone: 'Europe/Berlin',
      notes: 'Vormittag frei',
      share_with_management: true,
    })
    expect(savedId).toBe(generated)
    expect(rpc).toHaveBeenLastCalledWith('save_lecturer_availability', {
      p_id: generated,
      p_version: 0,
      p_payload: {
        kind: 'available',
        starts_at: '2026-05-04T09:00:00.000+02:00',
        ends_at: '2026-05-04T17:00:00.000+02:00',
        time_zone: 'Europe/Berlin',
        notes: 'Vormittag frei',
        share_with_management: true,
      },
    })

    await readMyAvailability(ctx, fromIso, toIso)
    expect(rpc).toHaveBeenCalledTimes(3)
    vi.restoreAllMocks()
  })

  it('sends existing id and version when updating an entry', async () => {
    const { ctx, rpc } = makeFixture(entryId)
    const savedId = await saveAvailability(ctx, {
      id: entryId,
      version: 3,
      kind: 'unavailable',
      starts_at: '2026-05-10T08:00:00.000Z',
      ends_at: '2026-05-10T12:00:00.000Z',
      time_zone: 'UTC',
      share_with_management: false,
    })
    expect(savedId).toBe(entryId)
    expect(rpc).toHaveBeenCalledWith('save_lecturer_availability', {
      p_id: entryId,
      p_version: 3,
      p_payload: {
        kind: 'unavailable',
        starts_at: '2026-05-10T08:00:00.000Z',
        ends_at: '2026-05-10T12:00:00.000Z',
        time_zone: 'UTC',
        notes: '',
        share_with_management: false,
      },
    })
  })

  it('removes an entry and invalidates cached reads', async () => {
    const { ctx, rpc } = makeFixture([sampleEntry])
    await readMyAvailability(ctx, fromIso, toIso)
    expect(rpc).toHaveBeenCalledTimes(1)

    rpc.mockReturnValueOnce({
      setHeader: () => ({
        abortSignal: async () => ({ data: null, error: null, status: 200 }),
      }),
    })
    await removeAvailability(ctx, entryId, 2)
    expect(rpc).toHaveBeenLastCalledWith('remove_lecturer_availability', {
      p_id: entryId,
      p_version: 2,
    })

    await readMyAvailability(ctx, fromIso, toIso)
    expect(rpc).toHaveBeenCalledTimes(3)
  })
})
