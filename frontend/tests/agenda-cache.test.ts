// @vitest-environment happy-dom
import { mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SupabaseClient } from '@supabase/supabase-js'
import AgendaResults from '../app/components/organisms/AgendaResults.vue'
import { assignmentRows, type Appointment } from '../app/lib/agenda'
import {
  AGENDA_FRESH_TTL_MS,
  AGENDA_MAX_MONTHS,
  AGENDA_STALE_WINDOW_MS,
  AGENDA_STORAGE_INDEX_KEY,
  AGENDA_STORAGE_PREFIX,
  adjacentMonths,
  agendaCacheStats,
  clearAgendaCache,
  invalidateAgendaCache,
  loadAgendaSource,
  monthsForDayRange,
  peekAgendaSource,
  shiftMonth,
  sliceAppointmentsToRange,
  writeAgendaSource,
} from '../app/lib/agenda-cache'
import { clearQueryCache, invalidateDomainCache } from '../app/lib/query-cache'

function createMemoryStorage(options?: { failAfter?: number; throwAlways?: boolean }): Storage & {
  dump: () => Map<string, string>
} {
  const data = new Map<string, string>()
  let writes = 0
  return {
    get length() {
      return data.size
    },
    clear() {
      data.clear()
    },
    getItem(key: string) {
      return data.get(key) ?? null
    },
    key(index: number) {
      return [...data.keys()][index] ?? null
    },
    removeItem(key: string) {
      data.delete(key)
    },
    setItem(key: string, value: string) {
      if (options?.throwAlways) {
        throw new DOMException('Quota exceeded', 'QuotaExceededError')
      }
      if (options?.failAfter !== undefined && writes >= options.failAfter && !data.has(key)) {
        throw new DOMException('Quota exceeded', 'QuotaExceededError')
      }
      writes++
      data.set(key, value)
    },
    dump() {
      return new Map(data)
    },
  }
}

function makeEvent(
  id: string,
  start: string,
  end: string,
  overrides: Partial<Appointment> = {},
): Appointment {
  return {
    id,
    start,
    end,
    title: `Event ${id}`,
    description: '',
    ...overrides,
  }
}

function setWindowStorage(session: Storage, local: Storage): void {
  Object.defineProperty(window, 'sessionStorage', { value: session, configurable: true })
  Object.defineProperty(window, 'localStorage', { value: local, configurable: true })
}

const actorA = '86027c97-4536-4518-878d-37aaf37a3c30'
const actorB = 'f0b22d52-44fb-4385-8e06-da7510b78647'
const zone = 'Europe/Berlin'

describe('agenda-cache', () => {
  let sessionStore: ReturnType<typeof createMemoryStorage>
  let originalSessionStorage: PropertyDescriptor | undefined
  let originalLocalStorage: PropertyDescriptor | undefined

  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-07-15T10:00:00.000Z'))
    originalSessionStorage = Object.getOwnPropertyDescriptor(window, 'sessionStorage')
    originalLocalStorage = Object.getOwnPropertyDescriptor(window, 'localStorage')
    sessionStore = createMemoryStorage()
    setWindowStorage(sessionStore, createMemoryStorage())
    clearAgendaCache()
  })

  afterEach(() => {
    clearAgendaCache()
    if (originalSessionStorage) {
      Object.defineProperty(window, 'sessionStorage', originalSessionStorage)
    }
    if (originalLocalStorage) {
      Object.defineProperty(window, 'localStorage', originalLocalStorage)
    }
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('evicts the least recently used month beyond 8 buckets from both memory and sessionStorage', () => {
    for (let m = 1; m <= AGENDA_MAX_MONTHS; m++) {
      const month = `2026-${String(m).padStart(2, '0')}`
      writeAgendaSource({ actor: actorA, scope: 'personal', zone, month, source: 'personal' }, [
        makeEvent(`e-${m}`, `${month}-10T09:00:00Z`, `${month}-10T10:00:00Z`),
      ])
    }
    expect(agendaCacheStats()).toMatchObject({ months: 8, persisted: 8 })

    // Promote 2026-01 to MRU so 2026-02 becomes the LRU bucket.
    expect(
      peekAgendaSource({ actor: actorA, scope: 'personal', zone, month: '2026-01', source: 'personal' })
        .state,
    ).toBe('fresh')

    writeAgendaSource({ actor: actorA, scope: 'personal', zone, month: '2026-09', source: 'personal' }, [
      makeEvent('e-9', '2026-09-10T09:00:00Z', '2026-09-10T10:00:00Z'),
    ])

    expect(agendaCacheStats()).toMatchObject({ months: 8, persisted: 8 })
    expect(
      peekAgendaSource({ actor: actorA, scope: 'personal', zone, month: '2026-01', source: 'personal' })
        .state,
    ).toBe('fresh')
    expect(
      peekAgendaSource({ actor: actorA, scope: 'personal', zone, month: '2026-02', source: 'personal' })
        .state,
    ).toBe('miss')
    expect(
      peekAgendaSource({ actor: actorA, scope: 'personal', zone, month: '2026-09', source: 'personal' })
        .state,
    ).toBe('fresh')

    const persistedIndex = JSON.parse(sessionStore.getItem(AGENDA_STORAGE_INDEX_KEY) ?? '[]') as Array<{
      id: string
      storageKey: string
    }>
    expect(persistedIndex).toHaveLength(8)
    expect(persistedIndex.some((entry) => entry.id.endsWith('::2026-02'))).toBe(false)
    expect(persistedIndex.some((entry) => entry.id.endsWith('::2026-09'))).toBe(true)
  })

  it('transitions from miss to fresh to stale to expired miss and serves fresh reads without calling loader', async () => {
    const key = {
      actor: actorA,
      scope: 'courses' as const,
      zone,
      month: '2026-07',
      source: 'courses' as const,
    }
    const rows = [makeEvent('c-1', '2026-07-08T10:00:00Z', '2026-07-08T12:00:00Z', { run: actorB })]

    expect(peekAgendaSource(key).state).toBe('miss')

    const loader = vi.fn(async () => rows)
    const first = await loadAgendaSource({ ...key, loader })
    expect(first).toEqual(rows)
    expect(loader).toHaveBeenCalledTimes(1)

    // Still fresh inside TTL.
    vi.advanceTimersByTime(AGENDA_FRESH_TTL_MS - 1_000)
    expect(peekAgendaSource(key).state).toBe('fresh')
    const second = await loadAgendaSource({ ...key, loader })
    expect(second).toEqual(rows)
    expect(loader).toHaveBeenCalledTimes(1)

    // Stale after TTL but within stale window.
    vi.advanceTimersByTime(2_000)
    const staleSnap = peekAgendaSource(key)
    expect(staleSnap.state).toBe('stale')
    expect(staleSnap.rows).toEqual(rows)

    // Force revalidation updates entry to fresh.
    const freshRows = [makeEvent('c-2', '2026-07-09T10:00:00Z', '2026-07-09T12:00:00Z', { run: actorB })]
    loader.mockResolvedValueOnce(freshRows)
    const refreshed = await loadAgendaSource({ ...key, loader, force: true })
    expect(refreshed).toEqual(freshRows)
    expect(loader).toHaveBeenCalledTimes(2)
    expect(peekAgendaSource(key).state).toBe('fresh')

    // Expired beyond TTL + stale window.
    vi.advanceTimersByTime(AGENDA_FRESH_TTL_MS + AGENDA_STALE_WINDOW_MS + 1)
    expect(peekAgendaSource(key)).toEqual({ state: 'miss', rows: [] })
  })

  it('deduplicates concurrent inflight reads and preserves background prefetch when one waiter aborts', async () => {
    const key = {
      actor: actorA,
      scope: 'personal' as const,
      zone,
      month: '2026-08',
      source: 'personal' as const,
    }
    const rows = [makeEvent('p-1', '2026-08-05T08:00:00Z', '2026-08-05T09:00:00Z')]
    let resolveLoader!: (value: Appointment[]) => void
    const loader = vi.fn(
      () =>
        new Promise<Appointment[]>((resolve) => {
          resolveLoader = resolve
        }),
    )

    const waiterController = new AbortController()
    const p1 = loadAgendaSource({ ...key, background: true, loader })
    const p2 = loadAgendaSource({ ...key, signal: waiterController.signal, loader })
    expect(loader).toHaveBeenCalledTimes(1)

    waiterController.abort(new DOMException('Cancelled', 'AbortError'))
    await expect(p2).rejects.toMatchObject({ name: 'AbortError' })

    resolveLoader(rows)
    expect(await p1).toEqual(rows)
    expect(peekAgendaSource(key).rows).toEqual(rows)
  })

  it('evicts cached data on 42501 denial during revalidation but retains it on transient failures', async () => {
    const key = {
      actor: actorA,
      scope: 'personal' as const,
      zone,
      month: '2026-07',
      source: 'assignments' as const,
    }
    const rows = [makeEvent('a-1', '2026-07-08T09:00:00Z', '2026-07-08T10:00:00Z', { job: actorB })]
    writeAgendaSource(key, rows)

    await expect(
      loadAgendaSource({
        ...key,
        force: true,
        loader: async () => {
          throw Object.assign(new Error('busy'), { status: 503 })
        },
      }),
    ).rejects.toThrow('busy')
    expect(peekAgendaSource(key).rows).toEqual(rows)

    await expect(
      loadAgendaSource({
        ...key,
        force: true,
        loader: async () => {
          throw Object.assign(new Error('denied'), { code: '42501', status: 403 })
        },
      }),
    ).rejects.toThrow('denied')
    expect(peekAgendaSource(key).state).toBe('miss')
  })

  it('isolates cache entries by actor (including colon-containing IDs), scope, and timezone', () => {
    const evA = makeEvent('a', '2026-07-02T10:00:00Z', '2026-07-02T11:00:00Z')
    const evB = makeEvent('b', '2026-07-02T10:00:00Z', '2026-07-02T11:00:00Z')
    const evCourses = makeEvent('c', '2026-07-02T10:00:00Z', '2026-07-02T11:00:00Z')
    const evUtc = makeEvent('u', '2026-07-02T10:00:00Z', '2026-07-02T11:00:00Z')

    writeAgendaSource({ actor: 'user:1', scope: 'personal', zone, month: '2026-07', source: 'personal' }, [
      evA,
    ])
    writeAgendaSource(
      { actor: 'user:1::personal', scope: 'personal', zone, month: '2026-07', source: 'personal' },
      [evB],
    )
    writeAgendaSource({ actor: 'user:1', scope: 'courses', zone, month: '2026-07', source: 'courses' }, [
      evCourses,
    ])
    writeAgendaSource(
      { actor: 'user:1', scope: 'personal', zone: 'UTC', month: '2026-07', source: 'personal' },
      [evUtc],
    )

    expect(
      peekAgendaSource({ actor: 'user:1', scope: 'personal', zone, month: '2026-07', source: 'personal' })
        .rows,
    ).toEqual([evA])
    expect(
      peekAgendaSource({
        actor: 'user:1::personal',
        scope: 'personal',
        zone,
        month: '2026-07',
        source: 'personal',
      }).rows,
    ).toEqual([evB])
    expect(
      peekAgendaSource({ actor: 'user:1', scope: 'courses', zone, month: '2026-07', source: 'courses' }).rows,
    ).toEqual([evCourses])
    expect(
      peekAgendaSource({
        actor: 'user:1',
        scope: 'personal',
        zone: 'UTC',
        month: '2026-07',
        source: 'personal',
      }).rows,
    ).toEqual([evUtc])

    invalidateAgendaCache('user:1')
    expect(
      peekAgendaSource({ actor: 'user:1', scope: 'personal', zone, month: '2026-07', source: 'personal' })
        .state,
    ).toBe('miss')
    expect(
      peekAgendaSource({
        actor: 'user:1::personal',
        scope: 'personal',
        zone,
        month: '2026-07',
        source: 'personal',
      }).rows,
    ).toEqual([evB])
  })

  it('clears L1 and L2 caches on clearQueryCache and agenda domain invalidation only', async () => {
    const key = {
      actor: actorA,
      scope: 'personal' as const,
      zone,
      month: '2026-07',
      source: 'personal' as const,
    }
    writeAgendaSource(key, [makeEvent('1', '2026-07-02T10:00:00Z', '2026-07-02T11:00:00Z')])

    // Unrelated domain invalidations leave agenda cache intact.
    invalidateDomainCache('finance', 'dashboard')
    expect(peekAgendaSource(key).state).toBe('fresh')

    // Agenda domain invalidation wipes both memory and sessionStorage.
    invalidateDomainCache('agenda', 'dashboard')
    expect(peekAgendaSource(key).state).toBe('miss')
    expect([...sessionStore.dump().keys()].filter((k) => k.startsWith(AGENDA_STORAGE_PREFIX))).toEqual([])

    // clearQueryCache wipes cached entries and aborts active inflight writes.
    writeAgendaSource(key, [makeEvent('2', '2026-07-03T10:00:00Z', '2026-07-03T11:00:00Z')])
    let seenSignal: AbortSignal | undefined
    let resolveFetch!: (rows: Appointment[]) => void
    const inflight = loadAgendaSource({
      ...key,
      month: '2026-08',
      loader: (signal) => {
        seenSignal = signal
        return new Promise((resolve) => {
          resolveFetch = resolve
        })
      },
    })

    clearQueryCache()
    expect(seenSignal?.aborted).toBe(true)
    resolveFetch([makeEvent('stale', '2026-08-03T10:00:00Z', '2026-08-03T11:00:00Z')])
    await inflight

    expect(peekAgendaSource(key).state).toBe('miss')
    expect(peekAgendaSource({ ...key, month: '2026-08' }).state).toBe('miss')
    expect([...sessionStore.dump().keys()].filter((k) => k.startsWith(AGENDA_STORAGE_PREFIX))).toEqual([])
  })

  it('hydrates persisted buckets from sessionStorage after module reload and ignores corrupted entries', async () => {
    const key = {
      actor: actorA,
      scope: 'courses' as const,
      zone,
      month: '2026-07',
      source: 'courses' as const,
    }
    const rows = [makeEvent('persisted-1', '2026-07-10T10:00:00Z', '2026-07-10T12:00:00Z', { run: actorB })]
    writeAgendaSource(key, rows)

    // Inject a corrupted bucket key alongside the valid one.
    sessionStore.setItem(`${AGENDA_STORAGE_PREFIX}b:corrupt`, '{not valid json')

    vi.resetModules()
    const reloaded = await import('../app/lib/agenda-cache')
    expect(reloaded.peekAgendaSource(key)).toMatchObject({ state: 'fresh', rows })

    // Corrupt index payload is safely discarded.
    sessionStore.setItem(AGENDA_STORAGE_INDEX_KEY, '{broken')
    vi.resetModules()
    const reloaded2 = await import('../app/lib/agenda-cache')
    expect(reloaded2.peekAgendaSource(key).state).toBe('miss')
    expect(sessionStore.getItem(AGENDA_STORAGE_INDEX_KEY)).toBeNull()
  })

  it('keeps working in memory when sessionStorage throws QuotaExceededError', () => {
    sessionStore = createMemoryStorage({ throwAlways: true })
    setWindowStorage(sessionStore, createMemoryStorage())

    const key = {
      actor: actorA,
      scope: 'personal' as const,
      zone,
      month: '2026-07',
      source: 'personal' as const,
    }
    const rows = [makeEvent('mem-only', '2026-07-12T08:00:00Z', '2026-07-12T09:00:00Z')]
    expect(() => writeAgendaSource(key, rows)).not.toThrow()
    expect(peekAgendaSource(key)).toMatchObject({ state: 'fresh', rows })
    expect(agendaCacheStats().persisted).toBe(0)
  })

  it('computes covering months, adjacent months, and deduplicated range slices accurately', () => {
    expect(shiftMonth('2026-01', -1)).toBe('2025-12')
    expect(shiftMonth('2026-12', 1)).toBe('2027-01')
    expect(adjacentMonths('2026-01')).toEqual(['2025-12', '2026-02'])
    expect(monthsForDayRange('2026-07-29', '2026-08-04')).toEqual(['2026-07', '2026-08'])
    expect(monthsForDayRange('2026-12-30', '2027-01-05')).toEqual(['2026-12', '2027-01'])

    const overlap = makeEvent('same', '2026-07-31T21:00:00Z', '2026-08-01T09:00:00Z')
    const jobSameId = makeEvent('same', '2026-08-01T10:00:00Z', '2026-08-01T12:00:00Z', { job: actorA })
    const outOfRange = makeEvent('out', '2026-08-10T10:00:00Z', '2026-08-10T12:00:00Z')
    const sliced = sliceAppointmentsToRange(
      [jobSameId, overlap, overlap, outOfRange],
      new Date('2026-07-29T00:00:00Z'),
      new Date('2026-08-05T00:00:00Z'),
    )
    expect(sliced).toEqual([overlap, jobSameId])
  })

  it('consumes inline organisation_id, organisation_name, and customer_name_fallback without extra metadata lookup', async () => {
    const start = new Date('2026-07-01T00:00:00Z')
    const end = new Date('2026-08-01T00:00:00Z')
    const rpc = vi.fn().mockReturnValueOnce({
      abortSignal: async () => ({
        data: {
          items: [
            {
              id: actorA,
              starts_at: '2026-07-08T10:00:00Z',
              ends_at: '2026-07-08T12:00:00Z',
              job_claims: {
                job_id: actorA,
                title: 'TypeScript Workshop',
                course_run_id: null,
                organisation_id: actorB,
                organisation_name: '',
                customer_name_fallback: 'Muster GmbH',
              },
            },
          ],
          has_more: false,
        },
      }),
    })
    const rows = await assignmentRows(
      { rpc } as unknown as SupabaseClient,
      actorA,
      start,
      end,
      new AbortController().signal,
    )
    expect(rpc).toHaveBeenCalledTimes(1)
    expect(rows[0]).toMatchObject({
      title: 'TypeScript Workshop',
      job: actorA,
      context: 'Muster GmbH',
      customer: true,
    })
  })

  it('retains succeeded and cached sources when a sibling source fails transiently or is denied', async () => {
    const coursesKey = {
      actor: actorA,
      scope: 'courses' as const,
      zone,
      month: '2026-07',
      source: 'courses' as const,
    }
    const eventsKey = {
      actor: actorA,
      scope: 'courses' as const,
      zone,
      month: '2026-07',
      source: 'events' as const,
    }
    const initialCourse = makeEvent('c-1', '2026-07-08T09:00:00Z', '2026-07-08T10:00:00Z', { run: actorB })
    const updatedCourse = makeEvent('c-2', '2026-07-09T09:00:00Z', '2026-07-09T10:00:00Z', { run: actorB })
    const cachedEvent = makeEvent('e-1', '2026-07-10T09:00:00Z', '2026-07-10T10:00:00Z', { published: true })
    writeAgendaSource(coursesKey, [initialCourse])
    writeAgendaSource(eventsKey, [cachedEvent])

    const transientBatch = await Promise.allSettled([
      loadAgendaSource({ ...coursesKey, force: true, loader: async () => [updatedCourse] }),
      loadAgendaSource({
        ...eventsKey,
        force: true,
        loader: async () => {
          throw Object.assign(new Error('unavailable'), { status: 503 })
        },
      }),
    ])
    expect(transientBatch[0]?.status).toBe('fulfilled')
    expect(transientBatch[1]?.status).toBe('rejected')
    expect(peekAgendaSource(coursesKey)).toMatchObject({ state: 'fresh', rows: [updatedCourse] })
    expect(peekAgendaSource(eventsKey).rows).toEqual([cachedEvent])

    const deniedBatch = await Promise.allSettled([
      loadAgendaSource({ ...coursesKey, force: true, loader: async () => [updatedCourse] }),
      loadAgendaSource({
        ...eventsKey,
        force: true,
        loader: async () => {
          throw Object.assign(new Error('denied'), { code: '42501', status: 403 })
        },
      }),
    ])
    expect(deniedBatch[0]?.status).toBe('fulfilled')
    expect(deniedBatch[1]?.status).toBe('rejected')
    expect(peekAgendaSource(coursesKey)).toMatchObject({ state: 'fresh', rows: [updatedCourse] })
    expect(peekAgendaSource(eventsKey).state).toBe('miss')
  })
})

describe('AgendaResults partial-failure resilience', () => {
  const courseItem = makeEvent('c-visible', '2026-07-08T09:00:00Z', '2026-07-08T10:00:00Z', {
    title: 'TypeScript Kurs',
    run: actorB,
  })
  const stubs = {
    AgendaMonth: {
      template: '<div data-testid="month-stub">month</div>',
    },
    AgendaWeek: {
      template: '<div data-testid="week-stub">week</div>',
    },
    AgendaList: {
      props: ['items'],
      template:
        '<ul data-testid="list-stub"><li v-for="entry in items" :key="entry.id">{{ entry.title }}</li></ul>',
    },
  }
  const baseProps = {
    monthly: true,
    day: '2026-07-08',
    days: ['2026-07-08'],
    zone,
    monthRows: new Map<string, Appointment[]>([['2026-07-08', [courseItem]]]),
    items: [courseItem],
    display: [courseItem],
  }

  it('keeps visible appointments and shows an inline retryable warning banner on partial failure', async () => {
    const wrapper = mount(AgendaResults, {
      props: {
        ...baseProps,
        warning: 'Veranstaltungen konnten nicht geladen werden. Vorhandene Termine bleiben sichtbar.',
        warningCanRetry: true,
      },
      global: { stubs },
    })

    const alert = wrapper.get('[role="alert"]')
    expect(alert.text()).toContain('Veranstaltungen konnten nicht geladen werden.')
    expect(wrapper.find('[data-testid="month-stub"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="list-stub"]').text()).toContain('TypeScript Kurs')
    expect(wrapper.text()).not.toContain('Der Dienst ist nicht erreichbar')

    await alert.get('button').trigger('click')
    expect(wrapper.emitted('retry')).toHaveLength(1)
    wrapper.unmount()
  })

  it('hides the retry button in the inline warning banner when failure is access-denied only', () => {
    const wrapper = mount(AgendaResults, {
      props: {
        ...baseProps,
        warning: 'Kein Zugriff auf Veranstaltungen. Vorhandene Termine bleiben sichtbar.',
        warningCanRetry: false,
      },
      global: { stubs },
    })

    const alert = wrapper.get('[role="alert"]')
    expect(alert.text()).toContain('Kein Zugriff auf Veranstaltungen.')
    expect(alert.find('button').exists()).toBe(false)
    expect(wrapper.get('[data-testid="list-stub"]').text()).toContain('TypeScript Kurs')
    wrapper.unmount()
  })

  it('suppresses the empty-day message while a partial warning is active and keeps full unavailable fallback', async () => {
    const partialEmpty = mount(AgendaResults, {
      props: {
        ...baseProps,
        display: [],
        warning: 'Aufträge konnten nicht geladen werden. Vorhandene Termine bleiben sichtbar.',
        warningCanRetry: true,
      },
      global: { stubs },
    })
    expect(partialEmpty.text()).not.toContain('Keine passenden Termine')
    partialEmpty.unmount()

    const fullFailure = mount(AgendaResults, {
      props: {
        ...baseProps,
        status: 'unavailable',
        message: 'Kurstermine konnten nicht geladen werden.',
        monthRows: new Map<string, Appointment[]>(),
        items: [],
        display: [],
      },
      global: { stubs },
    })
    expect(fullFailure.find('[role="alert"]').exists()).toBe(false)
    expect(fullFailure.text()).toContain('Kurstermine konnten nicht geladen werden.')
    await fullFailure.get('button').trigger('click')
    expect(fullFailure.emitted('retry')).toHaveLength(1)
    fullFailure.unmount()
  })
})
