// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, ref } from 'vue'
import AccountPasswordForm from '../app/components/templates/AccountPasswordForm.vue'
import AdminDirectory from '../app/components/templates/AdminDirectory.vue'
import LmsWorkspace from '../app/components/templates/LmsWorkspace.vue'
import AccountLayout from '../app/components/templates/AccountLayout.vue'
import LoginWorkspace from '../app/components/templates/LoginWorkspace.vue'
import type { AdminContext } from '../app/lib/admin'
import type { SettingsContext } from '../app/lib/account-settings'

const mocks = vi.hoisted(() => ({
  savePortalPassword: vi.fn(),
  recheck: vi.fn(),
  routePath: '/login',
  routeQuery: {} as Record<string, string>,
  routerReplace: vi.fn(),
  authenticated: null as unknown as { value: boolean },
  capabilities: null as unknown as { value: Record<string, unknown> },
  session: null as unknown as { value: Session | null },
  client: null as unknown as SupabaseClient,
  readPreference: vi.fn(),
  savePreference: vi.fn(),
}))

vi.mock('#imports', async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>()
  return {
    ...actual,
    useRuntimeConfig: () => ({
      public: {
        supabaseUrl: 'https://portal.example.invalid',
        supabasePublishableKey: 'anon-key',
        installationEdition: 'internal',
      },
    }),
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
      resolve: (path: string) => ({ matched: path.startsWith('/admin') ? [{}] : [] }),
    }),
  }
})

vi.mock('~/composables/useInstallation', () => ({
  useInstallation: () => ({
    capabilities: mocks.capabilities,
    state: ref('ready'),
    refresh: vi.fn(),
  }),
}))

vi.mock('~/composables/usePortal', () => ({
  usePortal: () => mocks.client,
}))

vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: mocks.session,
    authenticated: mocks.authenticated,
    supportSession: ref(null),
    permissions: ref([]),
    ready: ref(true),
    busy: ref(false),
    error: ref(''),
    notice: ref(''),
    connected: ref(false),
    factors: ref([]),
    enrollmentRequired: ref(false),
    enrollment: ref(null),
    passwordRequired: ref(false),
    linkType: ref(undefined),
    signIn: vi.fn(),
    signOut: vi.fn(),
    verify: vi.fn(),
    recheck: mocks.recheck,
    startEnrollment: vi.fn(),
    setPassword: vi.fn(),
    acceptLink: vi.fn(),
    dismissLink: vi.fn(),
    requestReset: vi.fn(),
  }),
}))

vi.mock('~/composables/usePortalBrand', () => ({
  usePortalBrand: () => ({ name: ref('Luminovia'), mark: ref('/logo.png') }),
}))

vi.mock('~/lib/portal-setup', () => ({
  validPassword: (value: string) => value.length >= 8,
  savePortalPassword: mocks.savePortalPassword,
}))

vi.mock('~/lib/account-settings', () => ({
  readPreference: mocks.readPreference,
  savePreference: mocks.savePreference,
  reorderLayout: (value: { widget_order: string[] }) => ({
    ...value,
    widget_order: [...value.widget_order].reverse(),
  }),
}))

vi.mock('~/components/templates/LearningDirectory.vue', () => ({
  default: defineComponent({ render: () => h('div', { 'data-test': 'learning-dir' }) }),
}))

const sampleSession = {
  user: { id: 'actor-1', email: 'user@example.invalid' },
  access_token: 'tok-1',
} as Session

const baseStubs = {
  UCard: defineComponent({
    setup:
      (_, { slots }) =>
      () =>
        h('div', slots.default?.()),
  }),
  UButton: defineComponent({
    props: { type: String, disabled: Boolean, icon: String },
    emits: ['click'],
    setup:
      (props, { slots, emit, attrs }) =>
      () =>
        h(
          'button',
          {
            ...attrs,
            type: props.type ?? 'button',
            disabled: props.disabled,
            'data-icon': props.icon,
            onClick: () => emit('click'),
          },
          slots.default?.(),
        ),
  }),
  UInput: defineComponent({
    props: { id: String, type: String, modelValue: { type: String, default: '' } },
    emits: ['update:modelValue'],
    setup:
      (props, { emit }) =>
      () =>
        h('input', {
          id: props.id,
          type: props.type,
          value: props.modelValue,
          onInput: (e: Event) => emit('update:modelValue', (e.target as HTMLInputElement).value),
        }),
  }),
  UAlert: defineComponent({
    props: { description: String, color: String, role: String },
    setup: (props) => () =>
      h('div', { 'data-test': 'alert', 'data-color': props.color, role: props.role }, props.description),
  }),
  UIcon: true,
  UCheckbox: defineComponent({
    props: { label: String, modelValue: Boolean },
    setup: (props) => () => h('label', props.label),
  }),
  PageTitle: true,
  PageHeader: defineComponent({
    props: { title: String, description: String },
    setup: (props) => () => h('header', [h('h2', props.title), h('p', props.description)]),
  }),
  SectionNav: true,
  AsyncState: defineComponent({
    props: { state: String, message: String },
    setup: (props) => () => h('div', { 'data-state': props.state }, props.message),
  }),
  NuxtLink: defineComponent({
    props: { to: [String, Object] },
    setup:
      (props, { slots }) =>
      () =>
        h('a', { href: String(props.to) }, slots.default?.()),
  }),
  LoginForm: true,
  AcademyPublicLinks: true,
}

describe('W2-B auth UX, gating and routing', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.routePath = '/login'
    mocks.routeQuery = {}
    mocks.authenticated = ref(false)
    mocks.capabilities = ref({ edition: 'internal', academy: false, lms: true, writable: true })
    mocks.session = ref<Session | null>(sampleSession)
    mocks.client = {
      auth: {
        mfa: {
          getAuthenticatorAssuranceLevel: vi.fn(async () => ({
            data: { currentLevel: 'aal2', nextLevel: 'aal2' },
            error: null,
          })),
        },
      },
    } as unknown as SupabaseClient
    vi.stubGlobal('navigator', { onLine: true })
  })

  it('keeps password inputs on offline or failed save, removes nested main, toggles visibility, and clears only on success', async () => {
    vi.stubGlobal('navigator', { onLine: false })
    const wrapper = mount(AccountPasswordForm, { global: { stubs: baseStubs } })
    expect(wrapper.find('main').exists()).toBe(false)

    const newPwd = wrapper.find('#account-new-password')
    const repeatPwd = wrapper.find('#account-repeat-password')
    expect(newPwd.attributes('type')).toBe('password')
    await wrapper.find('[aria-label="Passwort anzeigen"]').trigger('click')
    expect(wrapper.find('#account-new-password').attributes('type')).toBe('text')

    await newPwd.setValue('ValidPass1!')
    await repeatPwd.setValue('ValidPass1!')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(wrapper.text()).toContain('Keine Internetverbindung')
    expect((wrapper.find('#account-new-password').element as HTMLInputElement).value).toBe('ValidPass1!')

    vi.stubGlobal('navigator', { onLine: true })
    mocks.savePortalPassword.mockRejectedValueOnce(new Error('network'))
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect((wrapper.find('#account-new-password').element as HTMLInputElement).value).toBe('ValidPass1!')

    mocks.savePortalPassword.mockResolvedValueOnce(undefined)
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(wrapper.text()).toContain('Dein Passwort wurde geändert.')
  })

  it('honors only safe relative returnTo redirects in LoginWorkspace', async () => {
    mocks.routeQuery = { returnTo: '/settings?tab=security#top' }
    mocks.authenticated = ref(true)
    const ok = mount(LoginWorkspace, { global: { stubs: baseStubs } })
    await flushPromises()
    expect(mocks.routerReplace).toHaveBeenCalledWith('/settings?tab=security#top')
    ok.unmount()

    for (const unsafe of ['//evil.example', 'https://evil.example', '/\\evil.example', '/login?x=1']) {
      mocks.routerReplace.mockClear()
      mocks.routeQuery = { returnTo: unsafe }
      const bad = mount(LoginWorkspace, { global: { stubs: baseStubs } })
      await flushPromises()
      expect(mocks.routerReplace).toHaveBeenCalledWith('/')
      bad.unmount()
    }
  })

  it('renders platform links on /admin/platform for non-admin staff with mail.settings.manage', async () => {
    mocks.routePath = '/admin/platform'
    const ctx: AdminContext = {
      client: mocks.client,
      session: sampleSession,
      permissions: ['mail.settings.manage'],
      signal: new AbortController().signal,
      roles: ['management'],
      zone: 'Europe/Berlin',
    }
    const wrapper = mount(AdminDirectory, { props: { ctx }, global: { stubs: baseStubs } })
    await flushPromises()
    expect(wrapper.text()).toContain('Plattformbereiche')
    expect(wrapper.find('a[href="/admin/mail"]').exists()).toBe(true)
  })

  it('gates LmsWorkspace when capabilities.lms is false', async () => {
    mocks.capabilities = ref({ edition: 'internal', academy: false, lms: false, writable: true })
    const wrapper = mount(LmsWorkspace, { global: { stubs: baseStubs } })
    await flushPromises()
    expect(wrapper.find('[data-test="learning-dir"]').exists()).toBe(false)
    expect(wrapper.find('[data-state="denied"]').exists()).toBe(true)
  })

  it('role-filters AccountLayout widgets and skips loading when no widgets apply', async () => {
    const ctx: SettingsContext = {
      client: mocks.client,
      session: sampleSession,
      permissions: [],
      signal: new AbortController().signal,
      academy: false,
      writable: true,
    }
    const none = mount(AccountLayout, {
      props: { ctx, showTeachingDay: false, showFollowups: false },
      global: { stubs: baseStubs },
    })
    await flushPromises()
    expect(mocks.readPreference).not.toHaveBeenCalled()
    expect(none.text()).toContain('keine anpassbaren Übersichts-Widgets')
    none.unmount()

    mocks.readPreference.mockResolvedValueOnce({
      widget_order: ['teaching_day', 'followups'],
      hidden_widgets: [],
      version: 1,
    })
    const clientOnly = mount(AccountLayout, {
      props: { ctx, showTeachingDay: false, showFollowups: true },
      global: { stubs: baseStubs },
    })
    await flushPromises()
    expect(clientOnly.text()).toContain('Nachverfolgung')
    expect(clientOnly.text()).not.toContain('Unterrichtstag')
    clientOnly.unmount()
  })
})
