// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, ref } from 'vue'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { ActiveCompany, CompanyContext } from '../app/lib/company-directory'
import type { ManagedParticipant } from '../app/lib/company-participants'
import type { PeopleContext } from '../app/lib/people-details'
import { clearPortalQueries } from '../app/lib/query-client'

const actorA = '10000000-0000-4000-8000-000000000001'
const actorB = '20000000-0000-4000-8000-000000000002'
const targetId = '30000000-0000-4000-8000-000000000003'
const companyId = '40000000-0000-4000-8000-000000000004'
const runOne = '50000000-0000-4000-8000-000000000005'
const runTwo = '60000000-0000-4000-8000-000000000006'
const classId = '70000000-0000-4000-8000-000000000007'

const mockToastAdd = vi.fn()
const mockClientState = vi.hoisted(() => ({
  client: null as SupabaseClient | null,
  session: null as Session | null,
  permissions: [] as string[],
}))

vi.mock('#imports', async (importOriginal) => {
  const actual = await importOriginal<typeof import('#imports')>().catch(() => ({}))
  return {
    ...actual,
    useAppConfig: () => ({ ui: {} }),
    useToast: () => ({ add: mockToastAdd }),
  }
})
vi.mock('~/composables/usePortal', () => ({
  usePortal: () => mockClientState.client,
}))
vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: ref(mockClientState.session),
    permissions: ref(mockClientState.permissions),
  }),
}))

import PersonContactCard, {
  contactEmailLink,
  contactPhoneLink,
} from '../app/components/templates/PersonContactCard.vue'
import ProfileCoursesCard from '../app/components/templates/ProfileCoursesCard.vue'
import OfflineSchedulePanel from '../app/components/templates/OfflineSchedulePanel.vue'
import {
  clearOfflineSchedule,
  isOfflineStorageAvailable,
  isSnapshotValid,
  OFFLINE_SCHEDULE_MAX_DAYS,
  readOfflineSchedule,
  refreshOfflineSchedule,
  resetOfflineScheduleMemoryState,
  synchronizeOfflineScheduleActor,
} from '../app/lib/offline-schedule'
import {
  COMPANY_COURSE_ASSIGNMENT_LIMIT,
  useCompanyParticipantDetail,
} from '../app/composables/company/useCompanyParticipantDetail'

function createFakeIndexedDb() {
  const stores = new Map<string, Map<string, unknown>>()
  const getStore = (name: string) => {
    let map = stores.get(name)
    if (!map) {
      map = new Map()
      stores.set(name, map)
    }
    return map
  }
  const fakeDb = {
    objectStoreNames: { contains: (name: string) => stores.has(name) },
    createObjectStore: (name: string) => {
      getStore(name)
      return {}
    },
    onversionchange: null as (() => void) | null,
    close: vi.fn(),
    transaction: (storeName: string) => {
      const data = getStore(storeName)
      const tx = {
        oncomplete: null as (() => void) | null,
        onabort: null as (() => void) | null,
        onerror: null as (() => void) | null,
        abort: vi.fn(() => {
          queueMicrotask(() => tx.onabort?.())
        }),
        objectStore: () => ({
          get: (key: string) => {
            const req = { result: undefined as unknown, onsuccess: null as (() => void) | null }
            queueMicrotask(() => {
              req.result = data.get(key)
              req.onsuccess?.()
              queueMicrotask(() => tx.oncomplete?.())
            })
            return req
          },
          put: (value: unknown, key: string) => {
            data.set(key, structuredClone(value))
          },
          delete: (key: string) => {
            data.delete(key)
          },
        }),
      }
      return tx
    },
  }
  const indexedDB = {
    open: vi.fn(() => {
      const req = {
        result: fakeDb,
        onupgradeneeded: null as (() => void) | null,
        onblocked: null as (() => void) | null,
        onerror: null as (() => void) | null,
        onsuccess: null as (() => void) | null,
      }
      queueMicrotask(() => {
        if (!stores.has('snapshot')) req.onupgradeneeded?.()
        req.onsuccess?.()
      })
      return req
    }),
  }
  return { indexedDB, stores }
}

function makeRpcClient(
  userId: string,
  handler: (
    route: string,
    args: Record<string, unknown>,
  ) => { data: unknown; error?: unknown; status?: number },
) {
  const session = { user: { id: userId }, access_token: `tok-${userId}` } as Session
  const rpc = vi.fn((route: string, args: Record<string, unknown> = {}) => ({
    setHeader: () => ({
      abortSignal: async () => {
        const res = handler(route, args)
        return { data: res.data, error: res.error ?? null, status: res.status ?? (res.error ? 500 : 200) }
      },
    }),
  }))
  const client = {
    rpc,
    auth: {
      getSession: vi.fn().mockResolvedValue({ data: { session }, error: null }),
      getUser: vi.fn().mockResolvedValue({ data: { user: { id: userId } }, error: null }),
    },
  } as unknown as SupabaseClient
  return { client, session, rpc }
}

const commonStubs = {
  UCard: { template: '<div class="card"><slot name="header" /><slot /></div>' },
  UIcon: { props: ['name'], template: '<i :data-icon="name" />' },
  UAlert: {
    props: ['description', 'color'],
    template: '<div class="alert" role="alert">{{ description }}</div>',
  },
  UBadge: { props: ['color'], template: '<span class="badge"><slot /></span>' },
  UButton: {
    props: ['as', 'href', 'to', 'disabled', 'icon', 'loading'],
    emits: ['click'],
    template:
      '<a v-if="as === \'a\' || href || to" :href="href || to" class="btn-link"><slot /></a>' +
      '<button v-else type="button" :disabled="disabled" @click="$emit(\'click\')"><slot /></button>',
  },
  AsyncState: { props: ['state', 'message'], template: '<div class="async">{{ state }}</div>' },
}

describe('safe contact links', () => {
  it('validates mailto: and tel: schemes strictly and rejects injection payloads', () => {
    expect(contactEmailLink('anna.schmidt@example.invalid')).toBe('mailto:anna.schmidt%40example.invalid')
    expect(contactEmailLink('javascript:alert(1)')).toBeNull()
    expect(contactEmailLink('javascript:alert(1)@example.com')).toBeNull()
    expect(contactEmailLink('data:text/html,hi@example.com')).toBeNull()
    expect(contactEmailLink('a@b.de?subject=x')).toBe('mailto:a%40b.de%3Fsubject%3Dx')
    expect(contactEmailLink('a@b.de\r\nBcc:evil@x.de')).toBeNull()
    expect(contactEmailLink('a\\b@example.com')).toBeNull()
    expect(contactEmailLink('not-an-email')).toBeNull()
    expect(contactEmailLink(`${'a'.repeat(250)}@b.de`)).toBeNull()

    expect(contactPhoneLink('+49 40 123456')).toBe('tel:+4940123456')
    expect(contactPhoneLink('(030) 555-1234')).toBe('tel:0305551234')
    expect(contactPhoneLink('javascript:12345')).toBeNull()
    expect(contactPhoneLink('tel:+4940123')).toBeNull()
    expect(contactPhoneLink('12')).toBeNull()
    expect(contactPhoneLink('+123456789012345678901')).toBeNull()
  })
})

describe('PersonContactCard', () => {
  beforeEach(() => {
    mockToastAdd.mockReset()
  })

  it('renders safe mailto/tel links, copies with toast, and recovers after retry', async () => {
    let attempts = 0
    const { client, session, rpc } = makeRpcClient(actorA, (route) => {
      expect(route).toBe('person_contact')
      attempts++
      if (attempts === 1) return { data: null, error: { message: 'boom', code: '50000' }, status: 500 }
      return {
        data: {
          email: 'trainer@example.invalid',
          phone: '+49 40 987654',
        },
      }
    })
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })

    const ctx: PeopleContext = {
      client,
      session,
      roles: ['lecturer'],
      permissions: [],
      signal: new AbortController().signal,
    }
    const wrapper = mount(PersonContactCard, {
      props: { ctx, userId: targetId },
      global: { stubs: commonStubs },
    })
    await flushPromises()
    expect(wrapper.text()).toContain('Kontaktangaben konnten nicht geladen werden.')

    await wrapper.find('button').trigger('click')
    await flushPromises()
    expect(rpc).toHaveBeenCalledTimes(2)
    const hrefs = wrapper.findAll('a[href]').map((el) => el.attributes('href'))
    expect(hrefs).toEqual(['mailto:trainer%40example.invalid', 'tel:+4940987654'])

    await wrapper.findAll('button')[0]!.trigger('click')
    await flushPromises()
    expect(writeText).toHaveBeenCalledWith('trainer@example.invalid')
    expect(mockToastAdd).toHaveBeenCalledWith(expect.objectContaining({ color: 'success' }))
  })

  it('omits href for unsafe contact values and shows empty state when none shared', async () => {
    const { client, session } = makeRpcClient(actorA, () => ({
      data: { email: 'javascript:alert(1)', phone: null },
    }))
    const ctx: PeopleContext = {
      client,
      session,
      roles: ['lecturer'],
      permissions: [],
      signal: new AbortController().signal,
    }
    const wrapper = mount(PersonContactCard, {
      props: { ctx, userId: targetId },
      global: { stubs: commonStubs },
    })
    await flushPromises()
    expect(wrapper.findAll('a[href]')).toHaveLength(0)

    const empty = makeRpcClient(actorA, () => ({ data: { email: null, phone: null } }))
    const emptyWrapper = mount(PersonContactCard, {
      props: { ctx: { ...ctx, client: empty.client, session: empty.session }, userId: targetId },
      global: { stubs: commonStubs },
    })
    await flushPromises()
    expect(emptyWrapper.text()).toContain('Keine Kontaktangaben für dein Konto freigegeben.')
  })
})

describe('ProfileCoursesCard', () => {
  it('renders assigned courses with status badges and conditional links', async () => {
    const { client, session, rpc } = makeRpcClient(actorA, (route, args) => {
      expect(route).toBe('profile_courses')
      expect(args).toEqual({ p_user_id: targetId })
      return {
        data: [
          {
            course_run_id: runOne,
            title: 'Vue Grundlagen',
            time_zone: 'Europe/Berlin',
            starts_at: '2026-12-26T09:00:00Z',
            ends_at: '2026-12-27T17:00:00Z',
            state: 'upcoming',
            can_open: true,
            topic_ids: [],
          },
          {
            course_run_id: runTwo,
            title: 'Internes Seminar',
            time_zone: 'Europe/Berlin',
            starts_at: '2026-11-01T09:00:00Z',
            ends_at: '2026-11-02T17:00:00Z',
            state: 'past',
            can_open: false,
            topic_ids: [],
          },
        ],
      }
    })
    const ctx: PeopleContext = {
      client,
      session,
      roles: ['admin'],
      permissions: ['users.manage'],
      signal: new AbortController().signal,
    }
    const wrapper = mount(ProfileCoursesCard, {
      props: { ctx, userId: targetId },
      global: { stubs: commonStubs },
    })
    await flushPromises()
    expect(rpc).toHaveBeenCalledTimes(1)
    expect(wrapper.text()).toContain('Vue Grundlagen')
    expect(wrapper.text()).toContain('Bevorstehend')
    expect(wrapper.text()).toContain('Abgeschlossen')
    const links = wrapper.findAll('a[href]')
    expect(links).toHaveLength(1)
    expect(links[0]!.attributes('href')).toBe(`/courses?run=${runOne}&view=course`)
  })
})

describe('offline-schedule privacy, expiry, actor isolation & wipe hook', () => {
  const originalIdb = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB')
  const originalOnline = Object.getOwnPropertyDescriptor(navigator, 'onLine')

  beforeEach(() => {
    resetOfflineScheduleMemoryState()
    Object.defineProperty(navigator, 'onLine', { value: true, configurable: true })
  })

  afterEach(() => {
    if (originalIdb) Object.defineProperty(globalThis, 'indexedDB', originalIdb)
    else delete (globalThis as { indexedDB?: unknown }).indexedDB
    if (originalOnline) Object.defineProperty(navigator, 'onLine', originalOnline)
    vi.restoreAllMocks()
  })

  it('degrades gracefully when indexedDB is unavailable', async () => {
    Object.defineProperty(globalThis, 'indexedDB', { value: undefined, configurable: true })
    expect(isOfflineStorageAvailable()).toBe(false)
    expect(await readOfflineSchedule(actorA)).toBeNull()
    await expect(clearOfflineSchedule()).resolves.toBeUndefined()
    const { client, session } = makeRpcClient(actorA, () => ({ data: [] }))
    await expect(
      refreshOfflineSchedule({ client, session, permissions: [], signal: new AbortController().signal }),
    ).rejects.toThrow('offline_storage_unavailable')
  })

  it('enforces teaching-only payloads, actor isolation, expiry deletion, and cache-clear wipe', async () => {
    const { indexedDB, stores } = createFakeIndexedDb()
    Object.defineProperty(globalThis, 'indexedDB', { value: indexedDB, configurable: true })

    const baseNow = Date.parse('2026-12-25T10:00:00Z')
    vi.spyOn(Date, 'now').mockReturnValue(baseNow)

    // Reject private events without storing anything.
    const privateRpc = makeRpcClient(actorA, () => ({
      data: [
        {
          id: runOne,
          kind: 'private',
          title: 'Secret',
          starts_at: '2026-12-26T09:00:00Z',
          ends_at: '2026-12-26T10:00:00Z',
          time_zone: 'Europe/Berlin',
        },
      ],
    }))
    await expect(
      refreshOfflineSchedule({
        client: privateRpc.client,
        session: privateRpc.session,
        permissions: [],
        signal: new AbortController().signal,
      }),
    ).rejects.toThrow('offline_private_event_rejected')
    expect(stores.get('snapshot')?.get('current')).toBeUndefined()

    // Save valid teaching-only snapshot.
    const goodRpc = makeRpcClient(actorA, (route, args) => {
      expect(route).toBe('export_my_calendar')
      expect(args.p_include_private).toBe(false)
      return {
        data: [
          {
            id: runOne,
            kind: 'assignment',
            title: 'Rust Workshop',
            starts_at: '2026-12-26T09:00:00Z',
            ends_at: '2026-12-26T12:00:00Z',
            time_zone: 'Europe/Berlin',
          },
        ],
      }
    })
    const saved = await refreshOfflineSchedule({
      client: goodRpc.client,
      session: goodRpc.session,
      permissions: [],
      signal: new AbortController().signal,
    })
    expect(saved.items).toEqual([
      {
        title: 'Rust Workshop',
        starts_at: '2026-12-26T09:00:00Z',
        ends_at: '2026-12-26T12:00:00Z',
        time_zone: 'Europe/Berlin',
      },
    ])

    // Actor isolation: actor B cannot read actor A's snapshot.
    expect(await readOfflineSchedule(actorB, baseNow)).toBeNull()
    expect((await readOfflineSchedule(actorA, baseNow))?.items[0]?.title).toBe('Rust Workshop')

    // TTL > 7 days and future skew are rejected.
    expect(
      isSnapshotValid(
        {
          ...saved,
          expires_at: new Date(baseNow + (OFFLINE_SCHEDULE_MAX_DAYS + 1) * 86_400_000).toISOString(),
        },
        actorA,
        baseNow,
      ),
    ).toBe(false)
    expect(isSnapshotValid(saved, actorA, baseNow - 120_000)).toBe(false)

    // Expired snapshot is discarded from IndexedDB on read.
    const afterExpiry = baseNow + OFFLINE_SCHEDULE_MAX_DAYS * 86_400_000 + 1
    expect(await readOfflineSchedule(actorA, afterExpiry)).toBeNull()
    expect(stores.get('snapshot')?.get('current')).toBeUndefined()

    // Save again and verify cache-clear hook wipes IndexedDB immediately.
    await refreshOfflineSchedule({
      client: goodRpc.client,
      session: goodRpc.session,
      permissions: [],
      signal: new AbortController().signal,
    })
    expect(stores.get('snapshot')?.get('current')).toBeDefined()
    clearPortalQueries()
    await flushPromises()
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(stores.get('snapshot')?.get('current')).toBeUndefined()

    // Offline guard rejects save attempt.
    await synchronizeOfflineScheduleActor(actorA)
    Object.defineProperty(navigator, 'onLine', { value: false, configurable: true })
    await expect(
      refreshOfflineSchedule({
        client: goodRpc.client,
        session: goodRpc.session,
        permissions: [],
        signal: new AbortController().signal,
      }),
    ).rejects.toThrow('offline')
  })
})

describe('OfflineSchedulePanel', () => {
  const originalIdb = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB')
  const originalOnline = Object.getOwnPropertyDescriptor(navigator, 'onLine')

  afterEach(() => {
    resetOfflineScheduleMemoryState()
    if (originalIdb) Object.defineProperty(globalThis, 'indexedDB', originalIdb)
    if (originalOnline) Object.defineProperty(navigator, 'onLine', originalOnline)
  })

  it('disables save when offline and renders stored snapshot badges', async () => {
    const { indexedDB } = createFakeIndexedDb()
    Object.defineProperty(globalThis, 'indexedDB', { value: indexedDB, configurable: true })
    Object.defineProperty(navigator, 'onLine', { value: true, configurable: true })

    const { client, session } = makeRpcClient(actorA, () => ({
      data: [
        {
          id: runOne,
          kind: 'assignment',
          title: 'TypeScript Coaching',
          starts_at: '2026-12-26T09:00:00Z',
          ends_at: '2026-12-26T11:00:00Z',
          time_zone: 'Europe/Berlin',
        },
      ],
    }))
    mockClientState.client = client
    mockClientState.session = session
    await refreshOfflineSchedule({ client, session, permissions: [], signal: new AbortController().signal })

    Object.defineProperty(navigator, 'onLine', { value: false, configurable: true })
    const wrapper = mount(OfflineSchedulePanel, {
      props: { actor: actorA, zone: 'Europe/Berlin', embedded: true },
      global: { stubs: commonStubs },
    })
    await flushPromises()
    await new Promise((resolve) => setTimeout(resolve, 20))
    await flushPromises()

    expect(wrapper.text()).toContain('TypeScript Coaching')
    expect(wrapper.text()).toContain('Gespeichert:')
    expect(wrapper.text()).toContain('Gültig bis:')
    const saveButton = wrapper.findAll('button')[0]
    expect(saveButton?.attributes('disabled')).toBeDefined()
  })
})

describe('useCompanyParticipantDetail', () => {
  it('loads overview/history, edits reference with stale detection, assigns courses, and fetches exam results lazily', async () => {
    const company: ActiveCompany = {
      id: companyId,
      name: 'Acme GmbH',
      city: 'Hamburg',
      country: 'DE',
      industry: null,
      time_zone: 'Europe/Berlin',
      tags: [],
      archived_at: null,
    }
    const participant = ref<ManagedParticipant>({
      user_id: targetId,
      luminovia_user_id: 'LUM-42',
      display_name: 'Max Mustermann',
      joined_at: '2026-10-01T08:00:00Z',
      version: 1,
      company_reference: 'REF-1',
      class_id: classId,
      class_name: 'Klasse A',
    })
    const { client, session, rpc } = makeRpcClient(actorA, (route, args) => {
      if (route === 'company_participant_overview') {
        return {
          data: {
            items: [
              {
                run_id: runOne,
                title: 'Sicherheitskurs',
                time_zone: 'Europe/Berlin',
                starts_at: '2026-12-26T09:00:00Z',
                ends_at: '2026-12-26T17:00:00Z',
                status: 'enrolled',
                session_count: 2,
                present_count: 1,
                absent_count: 0,
                excused_count: 1,
              },
            ],
            has_more: false,
          },
        }
      }
      if (route === 'company_participant_history') {
        return {
          data: {
            items: [
              {
                id: 'evt-1',
                kind: 'reference_changed',
                occurred_at: '2026-12-20T09:00:00Z',
              },
            ],
            has_more: false,
          },
        }
      }
      if (route === 'set_company_participant_reference') {
        return { data: { company_reference: args.p_reference, version: 2 } }
      }
      if (route === 'assign_company_participant_courses') {
        return { data: null, error: { code: 'PT409', message: 'conflict' }, status: 409 }
      }
      if (route === 'published_course_exam_results') {
        return {
          data: {
            average: 88,
            results: [
              {
                run_id: runOne,
                course: 'Sicherheitskurs',
                title: 'Abschlussprüfung',
                score: 88,
                passed: true,
                published_at: '2026-12-22T12:00:00Z',
              },
            ],
          },
        }
      }
      return { data: { items: [], has_more: false } }
    })
    const ctx: CompanyContext = {
      client,
      session,
      permissions: ['courses.manage'],
      signal: new AbortController().signal,
    }
    const onUpdated = vi.fn()
    const scope = effectScope()
    const detail = scope.run(() =>
      useCompanyParticipantDetail({
        getCtx: () => ctx,
        getCompany: () => company,
        getParticipant: () => participant.value,
        isOpen: () => true,
        isLmsEnabled: () => true,
        getConfig: () => ({ supabaseUrl: 'https://example.invalid', supabasePublishableKey: 'anon' }),
        onUpdated,
      }),
    )!
    await flushPromises()
    expect(detail.overviewItems.value).toHaveLength(1)
    expect(detail.historyItems.value[0]?.kind).toBe('reference_changed')

    // Reference stale detection when participant version changes underneath draft.
    detail.setReferenceInput('REF-99')
    expect(detail.referenceStale.value).toBe(false)
    participant.value = { ...participant.value, version: 2 }
    await flushPromises()
    expect(detail.referenceStale.value).toBe(true)

    // Save after taking current version.
    detail.referenceDraft.value = null
    detail.setReferenceInput('REF-100')
    await detail.saveReference()
    expect(detail.referenceNotice.value).toBe('Referenz gespeichert.')
    expect(onUpdated).toHaveBeenCalled()

    // Course assignment cap & PT409 handling.
    for (let i = 0; i <= COMPANY_COURSE_ASSIGNMENT_LIMIT; i++) {
      detail.toggleAssignCourse(`00000000-0000-4000-8000-${String(i).padStart(12, '0')}`, true)
    }
    expect(detail.assignSelected.value).toHaveLength(COMPANY_COURSE_ASSIGNMENT_LIMIT)
    detail.assignSelected.value = [runTwo]
    await detail.submitAssignment()
    expect(detail.assignError.value).toContain('nicht mehr verfügbar')

    // Exam results load lazily on toggle.
    expect(rpc).not.toHaveBeenCalledWith('published_course_exam_results', expect.anything())
    detail.toggleExams()
    await flushPromises()
    expect(detail.examResults.value?.average).toBe(88)
    scope.stop()
  })
})
