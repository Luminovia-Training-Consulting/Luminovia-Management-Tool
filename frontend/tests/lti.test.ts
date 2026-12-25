// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { shallowRef } from 'vue'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import LtiSelectionCard from '../app/components/organisms/LtiSelectionCard.vue'
import LtiToolForm from '../app/components/organisms/LtiToolForm.vue'
import CourseLtiDynamicRegistration from '../app/components/organisms/CourseLtiDynamicRegistration.vue'
import CourseLtiTools from '../app/components/templates/CourseLtiTools.vue'
import {
  beginLtiDynamicRegistration,
  isHttpsUrl,
  ltiAuthorizeFields,
  ltiSessionMatches,
  parseLtiAuthorizeQuery,
  parseLtiDynamicRegistration,
  type LtiTool,
  type LtiToolList,
} from '../app/lib/lti'

const actorId = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const otherActorId = '53efe02c-35e5-4db4-bfa7-72b168d53a53'
const sessionA = '11111111-1111-4111-8111-111111111111'
const sessionB = '22222222-2222-4222-8222-222222222222'
const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const toolId = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const linkId = 'eafc64db-de0d-44cc-af22-1318245cf84e'

function makeJwt(sessionId: string, aal: 'aal1' | 'aal2' = 'aal2'): string {
  const payload = btoa(JSON.stringify({ session_id: sessionId, aal }))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '')
  return `hdr.${payload}.sig`
}

const sampleTool: LtiTool = {
  id: toolId,
  title: 'GeoGebra Lab',
  active: true,
  version: 2,
  client_id: 'geogebra-client',
  login_uri: 'https://tool.example/login',
  redirect_uri: 'https://tool.example/redirect',
  target_uri: 'https://tool.example/launch',
  can_select: true,
  can_withdraw: true,
  links: [{ id: linkId, title: 'Geometrie Modul 1' }],
}

const portalRef = shallowRef<SupabaseClient | null>(null)
const sessionRef = shallowRef<Session | null>(null)

vi.mock('#imports', async (importOriginal) => {
  const actual = await importOriginal<typeof import('#imports')>()
  return {
    ...actual,
    useRuntimeConfig: () => ({
      public: {
        supabaseUrl: 'https://api.luminovia.example/',
      },
    }),
  }
})

vi.mock('~/composables/usePortal', () => ({
  usePortal: () => portalRef.value,
}))

vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: sessionRef,
    ready: shallowRef(true),
    permissions: shallowRef<readonly string[]>([]),
  }),
}))

afterEach(() => {
  portalRef.value = null
  sessionRef.value = null
  vi.clearAllMocks()
})

describe('lti library helpers', () => {
  it('validates strict https URLs', () => {
    expect(isHttpsUrl('https://tool.example/launch?a=1')).toBe(true)
    expect(isHttpsUrl('http://tool.example/launch')).toBe(false)
    expect(isHttpsUrl('javascript:alert(1)')).toBe(false)
    expect(isHttpsUrl('not a url')).toBe(false)
  })

  it('matches only identical actor and native session boundary', () => {
    const base = { user: { id: actorId }, access_token: makeJwt(sessionA, 'aal2') }
    const same = { user: { id: actorId }, access_token: makeJwt(sessionA, 'aal2') }
    const otherUser = { user: { id: otherActorId }, access_token: makeJwt(sessionA, 'aal2') }
    const rotatedSession = { user: { id: actorId }, access_token: makeJwt(sessionB, 'aal2') }
    const downgradedAal = { user: { id: actorId }, access_token: makeJwt(sessionA, 'aal1') }
    const missingClaim = { user: { id: actorId }, access_token: 'opaque-token' }

    expect(ltiSessionMatches(base, same)).toBe(true)
    expect(ltiSessionMatches(base, otherUser)).toBe(false)
    expect(ltiSessionMatches(base, rotatedSession)).toBe(false)
    expect(ltiSessionMatches(base, downgradedAal)).toBe(false)
    expect(ltiSessionMatches(base, missingClaim)).toBe(false)
    expect(ltiSessionMatches(base, null)).toBe(false)
  })

  it('parses all 10 unique authorize query fields and rejects missing or duplicate ones', () => {
    const params = new URLSearchParams()
    for (const field of ltiAuthorizeFields) {
      params.set(field, `val-${field}`)
    }
    const parsed = parseLtiAuthorizeQuery(`?${params.toString()}`)
    expect(parsed.scope).toBe('val-scope')
    expect(parsed.state).toBe('val-state')
    expect(Object.keys(parsed)).toHaveLength(10)

    const missing = new URLSearchParams(params)
    missing.delete('nonce')
    expect(() => parseLtiAuthorizeQuery(`?${missing.toString()}`)).toThrow('lti_parameters')

    const duplicate = new URLSearchParams(params)
    duplicate.append('state', 'second-state')
    expect(() => parseLtiAuthorizeQuery(`?${duplicate.toString()}`)).toThrow('lti_parameters')

    const empty = new URLSearchParams(params)
    empty.set('login_hint', '')
    expect(() => parseLtiAuthorizeQuery(`?${empty.toString()}`)).toThrow('lti_parameters')
  })
})

describe('LtiSelectionCard', () => {
  it('emits publish and disables the publish button when published', async () => {
    const selection = {
      run_id: runId,
      title: 'Arbeitsblatt 3',
      target_uri: 'https://tool.example/resource/3',
      published: false,
      line_item: { label: 'Punkte', maximum: 20 },
    }
    const view = mount(LtiSelectionCard, {
      props: { selection, busy: false, published: false },
    })
    expect(view.text()).toContain('Arbeitsblatt 3')
    expect(view.text()).toContain('https://tool.example/resource/3')
    expect(view.text()).toContain('Punkte')
    expect(view.text()).toContain('20')

    const button = view.get('button')
    expect(button.attributes('disabled')).toBeUndefined()
    await button.trigger('click')
    expect(view.emitted('publish')).toHaveLength(1)

    await view.setProps({ published: true })
    expect(view.get('button').attributes('disabled')).toBeDefined()
    view.unmount()
  })
})

describe('LtiToolForm', () => {
  it('emits save with expected fields and sets client_id readonly when editing', async () => {
    const createView = mount(LtiToolForm, { props: { tool: null } })
    expect(createView.get('input[name="client_id"]').attributes('readonly')).toBeUndefined()

    await createView.get('input[name="title"]').setValue('  Neues Tool  ')
    await createView.get('input[name="client_id"]').setValue('client-123')
    await createView.get('input[name="login_uri"]').setValue('https://tool.example/login')
    await createView.get('input[name="redirect_uri"]').setValue('https://tool.example/redirect')
    await createView.get('input[name="target_uri"]').setValue('https://tool.example/target')
    await createView.get('[role="checkbox"]').trigger('click')
    await createView.get('form').trigger('submit')

    expect(createView.emitted('save')).toEqual([
      [
        {
          title: 'Neues Tool',
          client_id: 'client-123',
          login_uri: 'https://tool.example/login',
          redirect_uri: 'https://tool.example/redirect',
          target_uri: 'https://tool.example/target',
          active: true,
        },
      ],
    ])
    createView.unmount()

    const editView = mount(LtiToolForm, { props: { tool: sampleTool } })
    expect(editView.get('input[name="client_id"]').attributes('readonly')).toBeDefined()
    expect((editView.get('input[name="title"]').element as HTMLInputElement).value).toBe('GeoGebra Lab')
    editView.unmount()
  })
})

describe('CourseLtiTools', () => {
  it('loads tools, renders launch button and manager add/edit forms', async () => {
    const list: LtiToolList = {
      can_manage: true,
      can_launch: true,
      tools: [sampleTool],
    }
    const abortSignal = vi.fn().mockResolvedValue({ data: list, error: null })
    const rpc = vi.fn(() => ({ abortSignal }))
    portalRef.value = { rpc } as unknown as SupabaseClient
    sessionRef.value = {
      access_token: makeJwt(sessionA, 'aal2'),
      user: { id: actorId },
    } as Session

    const view = mount(CourseLtiTools, { props: { run: runId, readOnly: false } })
    await flushPromises()

    expect(rpc).toHaveBeenCalledWith('course_lti_tools', { p_run_id: runId })
    expect(view.get('button[aria-label="GeoGebra Lab öffnen"]').text()).toBe('GeoGebra Lab')
    expect(view.get('button[aria-label="Geometrie Modul 1 öffnen"]').text()).toBe('Geometrie Modul 1')

    const manageTrigger = await vi.waitFor(() => {
      const btn = view.findAll('button').find((b) => b.text().includes('Lernwerkzeuge verwalten'))
      expect(btn).toBeDefined()
      return btn!
    })
    await manageTrigger.trigger('click')
    await flushPromises()

    const addBtn = view.findAll('button').find((b) => b.text().includes('Lernwerkzeug registrieren'))
    expect(addBtn).toBeDefined()
    await addBtn!.trigger('click')
    const createClientInput = await vi.waitFor(() => {
      const el = document.body.querySelector<HTMLInputElement>('input[name="client_id"]')
      expect(el).not.toBeNull()
      return el!
    })
    expect(createClientInput.getAttribute('readonly')).toBeNull()

    const closeCreate = Array.from(document.body.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Abbrechen'),
    )
    closeCreate?.click()
    await flushPromises()

    const settingsTrigger = view
      .findAll('button')
      .find((b) => b.text().includes('Einstellungen für GeoGebra Lab'))
    expect(settingsTrigger).toBeDefined()
    await settingsTrigger!.trigger('click')
    await flushPromises()

    const editBtn = view.findAll('button').find((b) => b.text().includes('Registrierung bearbeiten'))
    expect(editBtn).toBeDefined()
    await editBtn!.trigger('click')
    await flushPromises()
    const editClientInput = document.body.querySelector<HTMLInputElement>('input[name="client_id"]')
    expect(editClientInput).not.toBeNull()
    expect(editClientInput?.getAttribute('readonly')).not.toBeNull()
    expect(view.text()).toContain('https://api.luminovia.example/functions/v1/learning-lti/jwks')

    view.unmount()
  })

  it('allows staff teachers to access Deep-Link selection, Withdraw, and AGS Grades without manager forms', async () => {
    const staffTool: LtiTool = {
      id: toolId,
      title: 'GeoGebra Lab',
      active: true,
      version: 2,
      view_grades: true,
      can_select: true,
      can_withdraw: true,
      links: [{ id: linkId, title: 'Geometrie Modul 1' }],
    }
    const list: LtiToolList = {
      can_manage: false,
      can_launch: true,
      tools: [staffTool],
    }
    const abortSignal = vi.fn().mockResolvedValue({ data: list, error: null })
    const rpc = vi.fn(() => ({ abortSignal }))
    portalRef.value = { rpc } as unknown as SupabaseClient
    sessionRef.value = {
      access_token: makeJwt(sessionA, 'aal2'),
      user: { id: actorId },
    } as Session

    const view = mount(CourseLtiTools, { props: { run: runId, readOnly: false } })
    await flushPromises()

    const staffTrigger = await vi.waitFor(() => {
      const btn = view.findAll('button').find((b) => b.text().includes('Lernwerkzeug-Funktionen'))
      expect(btn).toBeDefined()
      return btn!
    })
    await staffTrigger.trigger('click')
    await flushPromises()

    const settingsTrigger = view
      .findAll('button')
      .find((b) => b.text().includes('Einstellungen für GeoGebra Lab'))
    expect(settingsTrigger).toBeDefined()
    await settingsTrigger!.trigger('click')
    await flushPromises()

    expect(view.text()).toContain('Material aus Werkzeug auswählen')
    expect(view.text()).toContain('Geometrie Modul 1 ausblenden')
    expect(view.text()).toContain('AGS-Bewertungen')
    expect(view.text()).not.toContain('Lernwerkzeug registrieren')
    expect(view.text()).not.toContain('LTI Advantage (RSA-JWK & NRPS)')
    expect(view.text()).not.toContain('xAPI-Überwachung')

    view.unmount()
  })

  it('resyncs drafts on version change and pre-validates RSA public JWK JSON before submit', async () => {
    const CourseLtiToolSettings = (await import('../app/components/organisms/CourseLtiToolSettings.vue'))
      .default
    const wrapper = mount(CourseLtiToolSettings, {
      props: {
        manageOpen: true,
        canManage: true,
        tools: [{ ...sampleTool, version: 1, deep_link_uri: 'https://old.example/dl', nrps_enabled: false }],
        openTools: { [toolId]: true },
        editingId: '',
        saving: false,
        busy: false,
        formError: '',
      },
    })
    await flushPromises()

    const jwkInput = wrapper.get(`textarea#lti-jwk-${toolId}`)
    await jwkInput.setValue('{"kty":"EC","kid":"k1","x":"a","y":"b"}')
    const saveAdvBtn = wrapper.findAll('button').find((b) => b.text().includes('Advantage speichern'))
    await saveAdvBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.emitted('saveAdvantage')).toBeUndefined()
    expect(wrapper.text()).toContain('öffentlichen RSA-JWK')

    await wrapper.setProps({
      tools: [
        {
          ...sampleTool,
          version: 2,
          deep_link_uri: 'https://new.example/dl',
          nrps_enabled: true,
          tool_public_key: { kty: 'RSA', kid: 'k2', n: 'mod', e: 'AQAB' } as JsonWebKey & { kid?: string },
        },
      ],
    })
    await flushPromises()

    expect((wrapper.get(`input#lti-dl-${toolId}`).element as HTMLInputElement).value).toBe(
      'https://new.example/dl',
    )
    expect((wrapper.get(`textarea#lti-jwk-${toolId}`).element as HTMLTextAreaElement).value).toContain(
      '"kid": "k2"',
    )
    wrapper.unmount()
  })
})

describe('LTI dynamic registration', () => {
  const validJwk = { kty: 'RSA', kid: 'key-1', n: 'abc123', e: 'AQAB' }

  it('validates HTTPS same-origin endpoints and RSA public JWK JSON', () => {
    const parsed = parseLtiDynamicRegistration({
      initiation: 'https://tool.example/lti/register',
      jwks: 'https://tool.example/.well-known/jwks.json',
      key: JSON.stringify(validJwk),
      roster: true,
      grades: false,
    })
    expect(parsed.initiation).toBe('https://tool.example/lti/register')
    expect(parsed.key).toEqual(validJwk)

    expect(() =>
      parseLtiDynamicRegistration({
        initiation: 'http://tool.example/lti/register',
        jwks: 'http://tool.example/.well-known/jwks.json',
        key: JSON.stringify(validJwk),
        roster: false,
        grades: false,
      }),
    ).toThrow('lti_registration_origin')

    expect(() =>
      parseLtiDynamicRegistration({
        initiation: 'https://tool.example/lti/register',
        jwks: 'https://other.example/jwks.json',
        key: JSON.stringify(validJwk),
        roster: false,
        grades: false,
      }),
    ).toThrow('lti_registration_origin')

    expect(() =>
      parseLtiDynamicRegistration({
        initiation: 'https://tool.example/lti/register',
        jwks: 'https://tool.example/jwks.json',
        key: JSON.stringify({ kty: 'EC', kid: 'k' }),
        roster: false,
        grades: false,
      }),
    ).toThrow('lti_registration_key')
  })

  it('verifies redirect origin matches initiation origin', async () => {
    const invoke = vi
      .fn()
      .mockResolvedValueOnce({
        data: { redirect: 'https://tool.example/lti/register?registration_token=abc' },
        error: null,
      })
      .mockResolvedValueOnce({
        data: { redirect: 'https://evil.example/phish' },
        error: null,
      })
    const client = { functions: { invoke } } as unknown as SupabaseClient
    const redirect = await beginLtiDynamicRegistration(client, {
      course: runId,
      initiation: 'https://tool.example/lti/register',
      jwks: 'https://tool.example/jwks.json',
      key: validJwk,
      roster: true,
      grades: true,
    })
    expect(redirect).toBe('https://tool.example/lti/register?registration_token=abc')
    expect(invoke).toHaveBeenCalledWith('learning-lti', {
      body: {
        action: 'register',
        course: runId,
        initiation: 'https://tool.example/lti/register',
        jwks: 'https://tool.example/jwks.json',
        key: validJwk,
        roster: true,
        grades: true,
      },
    })

    await expect(
      beginLtiDynamicRegistration(client, {
        course: runId,
        initiation: 'https://tool.example/lti/register',
        jwks: 'https://tool.example/jwks.json',
        key: validJwk,
        roster: false,
        grades: false,
      }),
    ).rejects.toThrow('lti_registration')
  })

  it('emits register draft and renders provider link with reload action', async () => {
    const view = mount(CourseLtiDynamicRegistration, {
      props: { pending: false, redirect: '', error: '' },
    })
    await view.get('button').trigger('click')
    await flushPromises()
    await view.get('input[name="initiation"]').setValue('https://tool.example/lti/register')
    await view.get('input[name="jwks"]').setValue('https://tool.example/jwks.json')
    await view.get('textarea[name="key"]').setValue(JSON.stringify(validJwk))
    await view.get('form').trigger('submit')
    expect(view.emitted('register')).toHaveLength(1)

    await view.setProps({ redirect: 'https://tool.example/lti/register?token=1' })
    const link = view.get('a[target="_blank"]')
    expect(link.attributes('rel')).toBe('noopener noreferrer')
    expect(link.attributes('href')).toBe('https://tool.example/lti/register?token=1')
    const reloadBtn = view.findAll('button').find((b) => b.text().includes('Konfigurationen neu laden'))
    expect(reloadBtn).toBeDefined()
    await reloadBtn!.trigger('click')
    expect(view.emitted('reset')).toHaveLength(1)
    expect(view.emitted('refresh')).toHaveLength(1)
    view.unmount()
  })
})
