// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, ref } from 'vue'
import {
  clearPortalQueries,
  invalidateDomainQueries,
  portalBootstrapKey,
  setPortalQueryData,
} from '../app/lib/query-client'

const mocks = vi.hoisted(() => ({
  app: {} as object,
  sessionRef: null as unknown,
  authenticatedRef: null as unknown,
  clientRef: null as SupabaseClient | null,
  toastAdd: vi.fn(),
  unreadState: null as unknown,
  brandState: null as unknown,
  brandPin: null as unknown,
  runtimeConfig: {
    public: {
      installationId: '00000000-0000-4000-8000-000000000099',
      installationEdition: 'internal',
    },
  },
}))

vi.mock('#imports', () => ({
  useNuxtApp: () => mocks.app,
  useHead: () => {},
  useRuntimeConfig: () => mocks.runtimeConfig,
  useToast: () => ({ add: mocks.toastAdd }),
  useState: (key: string, init: () => unknown) => {
    if (key === 'luminovia-unread-notifications') return mocks.unreadState
    if (key === 'public-brand') return mocks.brandState
    if (key === 'public-brand-installation') return mocks.brandPin
    return ref(init())
  },
}))

vi.mock('~/composables/usePortal', () => ({
  usePortal: () => mocks.clientRef,
}))

vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: mocks.sessionRef,
    authenticated: mocks.authenticatedRef,
    permissions: ref<string[]>([]),
  }),
}))

import { useInstallation } from '../app/composables/useInstallation'
import { usePortalBrand } from '../app/composables/usePortalBrand'
import { useSessionRoles } from '../app/composables/useSessionRoles'
import { useUnreadNotifications } from '../app/composables/useUnreadNotifications'

const INSTALL_ID = '00000000-0000-4000-8000-000000000099'
const sessionA = { user: { id: 'actor-a' }, access_token: 'tok-a' } as Session
const sessionB = { user: { id: 'actor-b' }, access_token: 'tok-b' } as Session

describe('portal boot and polling composables', () => {
  const mounted: Array<{ unmount: () => void }> = []
  let originalOnLine: PropertyDescriptor | undefined

  function track<T extends { unmount: () => void }>(wrapper: T): T {
    mounted.push(wrapper)
    return wrapper
  }

  beforeEach(() => {
    vi.clearAllMocks()
    clearPortalQueries()
    mocks.app = {}
    mocks.sessionRef = ref<Session | null>(sessionA)
    mocks.authenticatedRef = ref(true)
    mocks.unreadState = ref(0)
    mocks.brandState = ref({ appearance: null, asset: null })
    mocks.brandPin = ref(INSTALL_ID)
    mocks.runtimeConfig = {
      public: { installationId: INSTALL_ID, installationEdition: 'internal' },
    }
    originalOnLine = Object.getOwnPropertyDescriptor(window.navigator, 'onLine')
    Object.defineProperty(window.navigator, 'onLine', { value: true, configurable: true })
  })

  afterEach(() => {
    while (mounted.length) mounted.pop()?.unmount()
    clearPortalQueries()
    if (originalOnLine) Object.defineProperty(window.navigator, 'onLine', originalOnLine)
    vi.useRealTimers()
  })

  it('clears stale actor unread notifications when switching actors offline and restarts polling after markRead', async () => {
    vi.useFakeTimers()
    const rpc = vi.fn((name: string) => {
      const result =
        name === 'notification_inbox'
          ? {
              data: {
                items: [
                  {
                    id: '00000000-0000-4000-8000-000000000001',
                    kind: 'notice',
                    title: 'Hallo',
                    body: 'Text',
                    route: '/',
                    created_at: '2026-01-01T10:00:00.000Z',
                    read_at: null,
                  },
                ],
                as_of: '2026-01-01T10:00:00.000Z',
                unread_count: 1,
                has_more: false,
                next_before_at: null,
                next_before_id: null,
              },
              error: null,
              status: 200,
            }
          : { data: null, error: { message: 'boom' }, status: 500 }
      const chain = {
        setHeader: () => chain,
        abortSignal: () => Promise.resolve(result),
      }
      return chain
    })
    mocks.clientRef = {
      rpc,
      auth: { getSession: vi.fn().mockResolvedValue({ data: { session: sessionA }, error: null }) },
    } as unknown as SupabaseClient

    let notifications!: ReturnType<typeof useUnreadNotifications>
    track(
      mount(
        defineComponent({
          setup() {
            notifications = useUnreadNotifications()
            notifications.startPolling()
            return () => null
          },
        }),
      ),
    )
    await flushPromises()
    expect(notifications.unreadCount.value).toBe(1)

    // Failed markRead rolls back, emits toast, and restarts polling timer.
    await notifications.markRead('00000000-0000-4000-8000-000000000001', true)
    await flushPromises()
    expect(notifications.unreadCount.value).toBe(1)
    expect(mocks.toastAdd).toHaveBeenCalledTimes(1)

    const callsBeforeTimer = rpc.mock.calls.filter(([name]) => name === 'notification_inbox').length
    vi.advanceTimersByTime(60_500)
    await flushPromises()
    expect(rpc.mock.calls.filter(([name]) => name === 'notification_inbox').length).toBeGreaterThan(
      callsBeforeTimer,
    )

    // Switching actor while offline must still reset previous actor's state.
    Object.defineProperty(window.navigator, 'onLine', { value: false, configurable: true })
    ;(mocks.sessionRef as { value: Session | null }).value = sessionB
    await notifications.refresh()
    expect(notifications.items.value).toEqual([])
    expect(notifications.unreadCount.value).toBe(0)

    // Cache clear hook resets state.
    clearPortalQueries()
    expect(notifications.unreadCount.value).toBe(0)
  })

  it('uses seeded roles, honors TTL, resets on clearPortalQueries, and busts cache on retry in useSessionRoles', async () => {
    vi.useFakeTimers()
    const rpc = vi.fn(() => {
      const chain = {
        setHeader: () => chain,
        abortSignal: () => Promise.resolve({ data: ['admin'], error: null, status: 200 }),
      }
      return chain
    })
    mocks.clientRef = {
      rpc,
      auth: { getSession: vi.fn().mockResolvedValue({ data: { session: sessionA }, error: null }) },
    } as unknown as SupabaseClient

    setPortalQueryData(portalBootstrapKey('actor-a', 'session_directory', 'roles'), ['lecturer'])
    let rolesApi!: ReturnType<typeof useSessionRoles>
    track(
      mount(
        defineComponent({
          setup() {
            rolesApi = useSessionRoles(() => true)
            return () => null
          },
        }),
      ),
    )
    await flushPromises()
    expect(rolesApi.roles.value).toEqual(['lecturer'])
    expect(rpc).not.toHaveBeenCalled()

    rolesApi.retry()
    await flushPromises()
    expect(rpc).toHaveBeenCalledTimes(1)
    expect(rolesApi.roles.value).toEqual(['admin'])

    clearPortalQueries()
    await flushPromises()
    expect(rolesApi.roles.value).toEqual([])
    expect(rolesApi.loaded.value).toBe(false)
  })

  it('removes 10s blind polling and reads seeded bootstrap capabilities in useInstallation', async () => {
    vi.useFakeTimers()
    mocks.runtimeConfig = {
      public: { installationId: INSTALL_ID, installationEdition: 'customer-managed' },
    }
    const rpc = vi.fn((name: string) => {
      const chain = {
        setHeader: () => chain,
        abortSignal: () =>
          Promise.resolve(
            name === 'portal_access'
              ? { data: true, error: null, status: 200 }
              : {
                  data: {
                    installation_id: INSTALL_ID,
                    edition: 'customer-managed',
                    licence_status: 'active',
                    lms_available: true,
                    marketplace_available: false,
                    company_premium_switch_available: false,
                  },
                  error: null,
                  status: 200,
                },
          ),
      }
      return chain
    })
    mocks.clientRef = {
      rpc,
      auth: { getSession: vi.fn().mockResolvedValue({ data: { session: sessionA }, error: null }) },
    } as unknown as SupabaseClient

    setPortalQueryData(portalBootstrapKey('actor-a', 'portal_access'), true)
    setPortalQueryData(portalBootstrapKey('actor-a', 'installation_capabilities'), {
      installation_id: INSTALL_ID,
      edition: 'customer-managed',
      licence_status: 'active',
      marketplace_available: false,
      company_premium_switch_available: false,
    })

    let installApi!: ReturnType<typeof useInstallation>
    track(
      mount(
        defineComponent({
          setup() {
            installApi = useInstallation()
            return () => null
          },
        }),
      ),
    )
    await flushPromises()
    expect(installApi.state.value).toBe('ready')
    expect(rpc).not.toHaveBeenCalled()

    // No 10s blind polling.
    vi.advanceTimersByTime(60_000)
    await flushPromises()
    expect(rpc).not.toHaveBeenCalled()

    // Domain invalidation triggers refresh.
    invalidateDomainQueries('installation')
    await flushPromises()
    expect(rpc).toHaveBeenCalled()
  })

  it('recovers immediately in usePortalBrand after a transient error without 30s lockout', async () => {
    let fail = true
    const rpc = vi.fn((name: string) => ({
      abortSignal: () => {
        if (fail) {
          return Promise.resolve({ data: null, error: { message: 'failed' }, status: 400 })
        }
        return Promise.resolve({
          data:
            name === 'academy_public_branding'
              ? {
                  installation_id: INSTALL_ID,
                  name: 'Luminovia Test',
                  short_name: 'LT',
                  theme_color: '#112233',
                  version: 1,
                }
              : { installation_id: INSTALL_ID, png_base64: null, version: 0 },
          error: null,
          status: 200,
        })
      },
    }))
    mocks.clientRef = { rpc } as unknown as SupabaseClient

    let brandApi!: ReturnType<typeof usePortalBrand>
    track(
      mount(
        defineComponent({
          setup() {
            brandApi = usePortalBrand()
            return () => null
          },
        }),
      ),
    )
    await flushPromises()
    expect(brandApi.name.value).toBe('Luminovia')

    fail = false
    await brandApi.refresh(false)
    await flushPromises()
    expect(brandApi.name.value).toBe('Luminovia Test')
  })
})
