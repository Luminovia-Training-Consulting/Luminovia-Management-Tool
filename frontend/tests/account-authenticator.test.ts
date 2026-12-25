// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, ref } from 'vue'
import AccountAuthenticator from '../app/components/templates/AccountAuthenticator.vue'
import type { SettingsContext } from '../app/lib/account-settings'

const initialSession = {
  user: { id: 'actor-1', email: 'user@example.invalid' },
  access_token: 'tok-aal1',
} as Session

const rotatedSession = {
  user: { id: 'actor-1', email: 'user@example.invalid' },
  access_token: 'tok-aal2',
} as Session

const mocks = vi.hoisted(() => ({
  sessionRef: null as unknown as { value: Session | null },
  verifyOptional: vi.fn(),
  authenticatorAvailable: vi.fn(async () => true),
  assertCurrent: vi.fn(),
}))

vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: mocks.sessionRef,
    verifyOptional: mocks.verifyOptional,
  }),
}))

vi.mock('~/lib/account-settings', () => ({
  authenticatorAvailable: mocks.authenticatorAvailable,
}))

vi.mock('~/lib/portal-setup', () => ({
  assertCurrent: mocks.assertCurrent,
  enrollAuthenticator: vi.fn(),
}))

vi.mock('~/lib/tones', () => ({
  portalCardClass: () => 'card',
}))

describe('AccountAuthenticator', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.sessionRef = ref<Session | null>(initialSession)
    vi.stubGlobal('navigator', { onLine: true })
    mocks.assertCurrent.mockImplementation(async (_client: SupabaseClient, expected: Session) => {
      if (expected.access_token !== mocks.sessionRef.value?.access_token) {
        throw new Error('session_changed')
      }
    })
  })

  it('reloads verified factors using the rotated session after verifyOptional', async () => {
    const listFactors = vi.fn(async () => ({
      data: {
        totp: [{ id: 'dev-1', status: 'verified', friendly_name: 'Handy' }],
      },
      error: null,
    }))
    const client = { auth: { mfa: { listFactors } } } as unknown as SupabaseClient
    const ctx: SettingsContext = {
      client,
      session: initialSession,
      signal: new AbortController().signal,
      permissions: [],
      academy: false,
      writable: true,
    }

    mocks.verifyOptional.mockImplementation(async () => {
      mocks.sessionRef.value = rotatedSession
    })

    const wrapper = mount(AccountAuthenticator, {
      props: { ctx },
      global: {
        stubs: {
          AuthenticatorSetup: true,
          UCard: defineComponent({
            setup(_, { slots }) {
              return () => h('div', slots.default?.())
            },
          }),
          USelect: true,
          UInput: defineComponent({
            props: { modelValue: { type: String, default: '' } },
            emits: ['update:modelValue'],
            setup(props, { emit }) {
              return () =>
                h('input', {
                  value: props.modelValue,
                  onInput: (e: Event) => emit('update:modelValue', (e.target as HTMLInputElement).value),
                })
            },
          }),
          UButton: defineComponent({
            props: { type: { type: String, default: 'button' }, disabled: Boolean },
            setup(props, { slots }) {
              return () => h('button', { type: props.type, disabled: props.disabled }, slots.default?.())
            },
          }),
          UAlert: defineComponent({
            props: { description: { type: String, default: '' } },
            setup(props) {
              return () => h('div', { 'data-test': 'alert' }, props.description)
            },
          }),
        },
      },
    })

    await flushPromises()
    expect(listFactors).toHaveBeenCalledTimes(1)

    await wrapper.find('input').setValue('123456')
    await wrapper.find('form').trigger('submit')
    await flushPromises()

    expect(mocks.verifyOptional).toHaveBeenCalledWith(initialSession, 'dev-1', '123456')
    expect(listFactors).toHaveBeenCalledTimes(2)
    expect(mocks.assertCurrent).toHaveBeenLastCalledWith(client, rotatedSession)
    expect(wrapper.text()).toContain('Authenticator bestätigt.')
  })

  it('enrolls with an optional custom device name and shows an AAL1 warning before removing the last factor', async () => {
    const enroll = vi.fn(async () => ({
      data: { id: 'dev-2', totp: { secret: 'SECRET', qr_code: 'data:image/svg+xml;base64,abc' } },
      error: null,
    }))
    const listFactors = vi.fn(async () => ({
      data: {
        totp: [{ id: 'dev-1', status: 'verified', friendly_name: 'Handy' }],
        all: [{ id: 'dev-1', factor_type: 'totp', status: 'verified', friendly_name: 'Handy' }],
      },
      error: null,
    }))
    const client = { auth: { mfa: { listFactors, enroll } } } as unknown as SupabaseClient
    const ctx: SettingsContext = {
      client,
      session: initialSession,
      signal: new AbortController().signal,
      permissions: [],
      academy: false,
      writable: true,
    }
    const wrapper = mount(AccountAuthenticator, {
      props: { ctx },
      global: {
        stubs: {
          AuthenticatorSetup: true,
          UCard: defineComponent({
            setup(_, { slots }) {
              return () => h('div', slots.default?.())
            },
          }),
          USelect: true,
          UInput: defineComponent({
            props: { id: String, modelValue: { type: String, default: '' } },
            emits: ['update:modelValue'],
            setup(props, { emit }) {
              return () =>
                h('input', {
                  id: props.id,
                  value: props.modelValue,
                  onInput: (e: Event) => emit('update:modelValue', (e.target as HTMLInputElement).value),
                })
            },
          }),
          UButton: defineComponent({
            props: { type: { type: String, default: 'button' }, disabled: Boolean },
            setup(props, { slots, attrs }) {
              return () =>
                h('button', { ...attrs, type: props.type, disabled: props.disabled }, slots.default?.())
            },
          }),
          UAlert: defineComponent({
            props: { description: { type: String, default: '' }, role: { type: String, default: '' } },
            setup(props) {
              return () => h('div', { 'data-test': 'alert', role: props.role }, props.description)
            },
          }),
        },
      },
    })
    await flushPromises()

    await wrapper.find('button').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('AAL1')
    expect(wrapper.text()).toContain('letztes bestätigtes Gerät')

    await wrapper.find('#totp-device-name').setValue('Arbeits-Handy')
    const enrollBtn = wrapper.findAll('button').find((btn) => btn.text().includes('Weiteres Gerät verbinden'))
    expect(enrollBtn).toBeDefined()
    await enrollBtn!.trigger('click')
    await flushPromises()
    expect(enroll).toHaveBeenCalledWith({
      factorType: 'totp',
      issuer: 'Luminovia',
      friendlyName: 'Arbeits-Handy',
    })
  })
})
