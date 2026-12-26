// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, ref } from 'vue'
import AccountRetention from '../app/components/templates/AccountRetention.vue'
import CommunicationHub from '../app/components/templates/CommunicationHub.vue'
import SettingsWorkspace from '../app/components/templates/SettingsWorkspace.vue'
import UserAccountMenu from '../app/components/molecules/UserAccountMenu.vue'
import type { SettingsContext } from '../app/lib/account-settings'

vi.mock('vue-router', () => ({
  RouterLink: defineComponent({
    props: { to: { type: [String, Object], required: true } },
    setup(props, { slots }) {
      return () => h('a', { href: String(props.to) }, slots.default?.())
    },
  }),
}))

const mocks = vi.hoisted(() => ({
  sessionRef: null as unknown,
  permissionsRef: null as unknown,
  rolesRef: null as unknown,
  rolesLoadedRef: null as unknown,
  capabilitiesRef: null as unknown,
  routePath: '/settings',
  routeQuery: {} as Record<string, string>,
  routerReplace: vi.fn(),
  retentionFn: vi.fn(),
  authenticatorFn: vi.fn(async () => false),
  readPreferenceFn: vi.fn(),
  savePreferenceFn: vi.fn(),
  client: {} as SupabaseClient,
}))

vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: mocks.sessionRef,
    permissions: mocks.permissionsRef,
    authenticated: ref(true),
  }),
}))

vi.mock('~/composables/usePortal', () => ({
  usePortal: () => mocks.client,
}))

vi.mock('~/composables/useInstallation', () => ({
  useInstallation: () => ({ capabilities: mocks.capabilitiesRef }),
}))

vi.mock('~/composables/useSessionRoles', () => ({
  useSessionRoles: () => ({
    roles: mocks.rolesRef,
    loaded: mocks.rolesLoadedRef,
  }),
}))

vi.mock('~/composables/useLocale', () => ({
  useLocale: () => ({
    locale: ref('de'),
    word: (de: string) => de,
  }),
}))

vi.mock('~/composables/useUnreadNotifications', () => ({
  useUnreadNotifications: () => ({ unreadCount: ref(0) }),
}))

vi.mock('#imports', async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>()
  return {
    ...actual,
    useHead: vi.fn(),
    useRoute: () => ({
      get path() {
        return mocks.routePath
      },
      get query() {
        return mocks.routeQuery
      },
    }),
    useRouter: () => ({
      replace: mocks.routerReplace,
    }),
  }
})

vi.mock('~/lib/account-settings', () => ({
  authenticatorAvailable: mocks.authenticatorFn,
  retention: mocks.retentionFn,
  readPreference: mocks.readPreferenceFn,
  savePreference: mocks.savePreferenceFn,
  reorderLayout: (value: { widget_order: string[] }) => ({
    ...value,
    widget_order: [...value.widget_order].reverse(),
  }),
}))

vi.mock('~/components/templates/AccountPanel.vue', () => ({
  default: defineComponent({ render: () => h('div', { 'data-test': 'account-panel' }) }),
}))
vi.mock('~/components/templates/AccountDelivery.vue', () => ({
  default: defineComponent({ render: () => h('div', { 'data-test': 'account-delivery' }) }),
}))

const sampleSession = {
  user: { id: 'actor-1', email: 'user@example.invalid' },
  access_token: 'tok-settings',
} as Session

const tabsStub = defineComponent({
  props: { items: { type: Array, default: () => [] } },
  setup(props) {
    return () =>
      h(
        'div',
        { 'data-test': 'tabs' },
        (props.items as Array<{ value: string; label: string }>).map((item) =>
          h('button', { 'data-tab': item.value }, item.label),
        ),
      )
  },
})

const popoverStub = defineComponent({
  setup(_, { slots }) {
    return () => h('div', [slots.default?.(), slots.content?.()])
  },
})

const routerLinkStub = defineComponent({
  props: { to: { type: [String, Object], required: true } },
  setup(props, { slots }) {
    return () => h('a', { href: String(props.to) }, slots.default?.())
  },
})

describe('Settings tabs, AccountRetention fallback, and 403 link gating', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.routePath = '/settings'
    mocks.routeQuery = {}
    mocks.sessionRef = ref<Session | null>(sampleSession)
    mocks.permissionsRef = ref<string[]>([])
    mocks.rolesRef = ref<string[]>([])
    mocks.rolesLoadedRef = ref(true)
    mocks.capabilitiesRef = ref({ edition: 'internal', academy: false, lms: true, writable: true })
    mocks.client = {} as SupabaseClient
    mocks.retentionFn.mockResolvedValue(null)
  })

  it('shows only account tab in internal portal for guest and participant-only users', async () => {
    const stubs = {
      UTabs: tabsStub,
      Tabs: tabsStub,
      PageHeader: true,
      AsyncState: true,
      UAlert: true,
      Alert: true,
      UButton: true,
      Button: true,
      UIcon: true,
      Icon: true,
      AccountRetention: true,
    }
    for (const roles of [['guest'], ['participant']]) {
      mocks.rolesRef = ref(roles)
      const wrapper = mount(SettingsWorkspace, { global: { stubs } })
      await flushPromises()
      const tabKeys = wrapper.findAll('button[data-tab]').map((b) => b.attributes('data-tab'))
      expect(tabKeys).toEqual(['account', 'security'])
      wrapper.unmount()
    }
  })

  it('gates retention strictly on (admin || owner) && users.manage and keeps appearance/notifications for operational users', async () => {
    const stubs = {
      UTabs: tabsStub,
      Tabs: tabsStub,
      PageHeader: true,
      AsyncState: true,
      UAlert: true,
      Alert: true,
      UButton: true,
      Button: true,
      UIcon: true,
      Icon: true,
      AccountRetention: true,
    }
    // Non-admin with users.manage must not see retention tab.
    mocks.rolesRef = ref(['management'])
    mocks.permissionsRef = ref(['users.manage'])
    const nonAdmin = mount(SettingsWorkspace, { global: { stubs } })
    await flushPromises()
    expect(nonAdmin.findAll('button[data-tab]').map((b) => b.attributes('data-tab'))).toEqual([
      'account',
      'security',
      'appearance',
      'notifications',
    ])
    nonAdmin.unmount()

    // Admin with users.manage sees retention tab.
    mocks.rolesRef = ref(['admin'])
    mocks.permissionsRef = ref(['users.manage'])
    const admin = mount(SettingsWorkspace, { global: { stubs } })
    await flushPromises()
    expect(admin.findAll('button[data-tab]').map((b) => b.attributes('data-tab'))).toEqual([
      'account',
      'security',
      'appearance',
      'notifications',
      'retention',
    ])
    admin.unmount()

    // Academy edition keeps notifications tab even without operational roles, hides appearance and retention.
    mocks.rolesRef = ref(['participant'])
    mocks.permissionsRef = ref([])
    mocks.capabilitiesRef = ref({ edition: 'customer-managed', academy: true, lms: true, writable: true })
    const academy = mount(SettingsWorkspace, { global: { stubs } })
    await flushPromises()
    expect(academy.findAll('button[data-tab]').map((b) => b.attributes('data-tab'))).toEqual([
      'account',
      'security',
      'notifications',
    ])
    academy.unmount()
  })

  it('honors ?tab= deep-link query param in SettingsWorkspace when tab is available', async () => {
    const modelSpy = vi.fn()
    const trackingTabs = defineComponent({
      props: { modelValue: { type: String, default: '' }, items: { type: Array, default: () => [] } },
      setup(props) {
        return () => {
          modelSpy(props.modelValue)
          return h(
            'div',
            { 'data-test': 'tabs', 'data-active': props.modelValue },
            (props.items as Array<{ value: string; label: string }>).map((item) =>
              h('button', { 'data-tab': item.value }, item.label),
            ),
          )
        }
      },
    })
    const stubs = {
      UTabs: trackingTabs,
      Tabs: trackingTabs,
      PageHeader: true,
      AsyncState: true,
      UAlert: true,
      Alert: true,
      UButton: true,
      Button: true,
      UIcon: true,
      Icon: true,
      AccountRetention: true,
    }
    mocks.routeQuery = { tab: 'retention' }
    mocks.rolesRef = ref(['admin'])
    mocks.permissionsRef = ref(['users.manage'])
    const admin = mount(SettingsWorkspace, { global: { stubs } })
    await flushPromises()
    expect(admin.find('[data-test="tabs"]').attributes('data-active')).toBe('retention')
    admin.unmount()

    mocks.rolesRef = ref(['guest'])
    mocks.permissionsRef = ref([])
    const guest = mount(SettingsWorkspace, { global: { stubs } })
    await flushPromises()
    expect(guest.find('[data-test="tabs"]').attributes('data-active')).toBe('account')
    guest.unmount()
  })

  it('renders loading and unavailable fallbacks in AccountRetention instead of a blank view', async () => {
    let resolvePolicy!: (value: null) => void
    mocks.retentionFn.mockImplementationOnce(
      () =>
        new Promise<null>((resolve) => {
          resolvePolicy = resolve
        }),
    )
    const ctx: SettingsContext = {
      client: {} as SupabaseClient,
      session: sampleSession,
      permissions: ['users.manage'],
      signal: new AbortController().signal,
      academy: false,
      writable: true,
    }
    const cardStub = { template: '<div data-test="card"><slot /></div>' }
    const wrapper = mount(AccountRetention, {
      props: { ctx },
      global: {
        stubs: {
          UCard: cardStub,
          Card: cardStub,
          AsyncState: {
            props: ['state', 'message'],
            template: '<div :data-state="state">{{ message }}</div>',
          },
        },
      },
    })

    expect(wrapper.find('[data-state="loading"]').exists()).toBe(true)
    resolvePolicy(null)
    await flushPromises()
    expect(wrapper.find('[data-state="unavailable"]').exists()).toBe(true)
    expect(wrapper.text()).toContain('nicht verfügbar')
    wrapper.unmount()
  })

  it('hides /files and /profile/contracts in UserAccountMenu when disabled', async () => {
    const stubs = {
      UPopover: popoverStub,
      Popover: popoverStub,
      RouterLink: routerLinkStub,
      UAvatar: true,
      Avatar: true,
      UIcon: true,
      Icon: true,
      UButton: true,
      Button: true,
      USeparator: true,
      Separator: true,
      UBadge: true,
      Badge: true,
      ThemePicker: true,
      PortalToggleGroup: true,
    }
    const restricted = mount(UserAccountMenu, {
      props: {
        theme: 'light',
        portal: true,
        canViewFiles: false,
        canViewContracts: false,
      },
      global: { stubs },
    })
    await flushPromises()
    const restrictedHrefs = restricted.findAll('a').map((a) => a.attributes('href'))
    expect(restrictedHrefs).toEqual(['/profile', '/settings'])
    restricted.unmount()

    const operational = mount(UserAccountMenu, {
      props: {
        theme: 'light',
        portal: true,
        canViewFiles: true,
        canViewContracts: true,
      },
      global: { stubs },
    })
    await flushPromises()
    const operationalHrefs = operational.findAll('a').map((a) => a.attributes('href'))
    expect(operationalHrefs).toEqual(['/profile', '/files', '/profile/contracts', '/settings'])
    operational.unmount()
  })

  it('hides /announcements and /chats/forum in CommunicationHub for participant and guest roles', async () => {
    const stubs = {
      NuxtLink: routerLinkStub,
      PageHeader: true,
      UCard: { template: '<div><slot /></div>' },
      Card: { template: '<div><slot /></div>' },
      UButton: true,
      Button: true,
      UBadge: true,
      Badge: true,
      UIcon: true,
      Icon: true,
    }
    for (const roles of [['participant'], ['guest']]) {
      mocks.rolesRef = ref(roles)
      mocks.permissionsRef = ref([])
      const wrapper = mount(CommunicationHub, { global: { stubs } })
      await flushPromises()
      const hrefs = wrapper.findAll('a').map((a) => a.attributes('href'))
      expect(hrefs).toEqual(['/chat', '/notifications'])
      wrapper.unmount()
    }

    mocks.rolesRef = ref(['client'])
    const clientHub = mount(CommunicationHub, { global: { stubs } })
    await flushPromises()
    expect(clientHub.findAll('a').map((a) => a.attributes('href'))).toEqual([
      '/chat',
      '/announcements',
      '/notifications',
    ])
    clientHub.unmount()
  })
})
