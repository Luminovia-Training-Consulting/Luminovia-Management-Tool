// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import {
  CUSTOMER_DRAFT_MAX_CHARS,
  analyzeCustomerDraft,
  createCustomerDraftScaffold,
  formatBytesReadable,
  safeThemeColor,
  updateDraftField,
} from '../app/composables/admin/useAdminCustomerWizard'
import { academyCustomerDraftSchema } from '../shared/branding/academy-customer-draft-schema'
import { brandColorPresets, type AdminContext } from '../app/lib/admin'
import AdminCustomer from '../app/components/templates/AdminCustomer.vue'

const actorId = '86027c97-4536-4518-878d-37aaf37a3c30'
const companyId = '72965a78-2499-4edd-bddc-4c885caaa430'

function makeAdminCtx(overrides: {
  companies?: { id: string; name: string }[]
  setup?: { revision: number; settings: Record<string, unknown> | null }
  saveReply?: { revision: number; settings: Record<string, unknown> | null }
}) {
  const session = { user: { id: actorId }, access_token: 'tok' } as Session
  const companies = overrides.companies ?? [{ id: companyId, name: 'Beispiel Akademie GmbH' }]
  const setup = overrides.setup ?? { revision: 0, settings: null }
  const rpc = vi.fn((fn: string, params?: Record<string, unknown>) => ({
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => {
      if (fn === 'organisation_directory') {
        return { data: companies }
      }
      if (fn === 'academy_customer_setup') {
        if (params?.p_settings === null) return { data: setup }
        return { data: overrides.saveReply ?? { revision: setup.revision + 1, settings: params?.p_settings } }
      }
      throw new Error(`Unexpected RPC: ${fn}`)
    },
  }))
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
  } as unknown as SupabaseClient
  const ctx: AdminContext = {
    client,
    session,
    signal: new AbortController().signal,
    permissions: ['organisations.manage'],
    roles: ['admin'],
    zone: 'Europe/Berlin',
  }
  return { ctx, rpc }
}

function findButton(wrapper: ReturnType<typeof mount>, text: string) {
  return wrapper.findAll('button').find((node) => node.text().includes(text))
}

describe('useAdminCustomerWizard helpers', () => {
  it('builds a schema-valid scaffold prefilled with the company name', () => {
    const scaffold = createCustomerDraftScaffold('Nordlicht Schulung GmbH')
    const parsed = academyCustomerDraftSchema.parse(scaffold)
    expect(parsed.legal_customer_name).toBe('Nordlicht Schulung GmbH')
    expect(parsed.branding.short_name).toBe('Nordlicht')
    expect(parsed.branding.theme_color).toBe(brandColorPresets[0].value)
    expect(parsed.initial_administrator.username).toBeNull()
  })

  it('tracks syntax errors without echoing sensitive content and maps step errors', () => {
    const broken = analyzeCustomerDraft('{"secret":"top-secret-value",')
    expect(broken.parsedObject).toBeNull()
    expect(broken.syntaxError).toContain('JSON_SYNTAX')
    expect(broken.syntaxError).not.toContain('top-secret-value')

    const scaffold = createCustomerDraftScaffold('Demo GmbH')
    const invalid = {
      ...scaffold,
      purpose: 'customer',
      branding: {
        ...(scaffold.branding as Record<string, unknown>),
        theme_color: 'invalid-color',
        approved_assets_reference: ' bad',
      },
      target: {
        ...(scaffold.target as Record<string, unknown>),
        portal_origin: 'https://academy.example.org',
        runtime_directory: '/opt/luminovia-portal/sub',
      },
      licence: {
        ...(scaffold.licence as Record<string, unknown>),
        release_commit: '0'.repeat(40),
      },
      extra_field: true,
    }
    const result = analyzeCustomerDraft(JSON.stringify(invalid, null, 2))
    expect(result.validated).toBeNull()
    expect(result.fieldErrors['branding.theme_color']).toBeTruthy()
    expect(result.fieldErrors['branding.approved_assets_reference']).toBeTruthy()
    expect(result.fieldErrors['target.portal_origin']).toBeTruthy()
    expect(result.fieldErrors['target.runtime_directory']).toBeTruthy()
    expect(result.fieldErrors['licence.release_commit']).toBeTruthy()
    expect(result.stepErrorCounts.brand).toBeGreaterThanOrEqual(1)
    expect(result.stepErrorCounts.target).toBe(2)
    expect(result.stepErrorCounts.assets).toBe(1)
    expect(result.stepErrorCounts.support).toBe(1)
    expect(result.schemaIssue).not.toContain('invalid-color')
  })

  it('evaluates payload size thresholds against CUSTOMER_DRAFT_MAX_CHARS', () => {
    const warnText = 'a'.repeat(Math.ceil(CUSTOMER_DRAFT_MAX_CHARS * 0.76))
    expect(analyzeCustomerDraft(warnText).sizeTone).toBe('warning')
    const overText = 'a'.repeat(CUSTOMER_DRAFT_MAX_CHARS + 10)
    const over = analyzeCustomerDraft(overText)
    expect(over.overLimit).toBe(true)
    expect(over.sizeTone).toBe('error')
  })

  it('syncs wizard edits immutably while preserving unknown keys and optional/nullable semantics', () => {
    const scaffold = { ...createCustomerDraftScaffold('Sync AG'), custom_operator_note: 'keep-me' }
    const withBrand = updateDraftField(scaffold, ['branding', 'name'], 'Neue Akademie')
    expect(withBrand).toBeTruthy()
    const parsedBrand = JSON.parse(withBrand!) as Record<string, unknown>
    expect(parsedBrand.custom_operator_note).toBe('keep-me')

    const withPackage = updateDraftField(
      parsedBrand,
      ['licence', 'lms_package'],
      'premium',
      'optional-string',
    )
    expect((JSON.parse(withPackage!).licence as Record<string, unknown>).lms_package).toBe('premium')

    const withoutPackage = updateDraftField(
      JSON.parse(withPackage!),
      ['licence', 'lms_package'],
      '',
      'optional-string',
    )
    expect('lms_package' in (JSON.parse(withoutPackage!).licence as Record<string, unknown>)).toBe(false)

    const clearedUser = updateDraftField(
      JSON.parse(withoutPackage!),
      ['initial_administrator', 'username'],
      '   ',
      'nullable-string',
    )
    expect((JSON.parse(clearedUser!).initial_administrator as Record<string, unknown>).username).toBeNull()

    const clearedSeats = updateDraftField(
      JSON.parse(clearedUser!),
      ['licence', 'limits', 'seat_count'],
      '',
      'number',
    )
    expect(
      ((JSON.parse(clearedSeats!).licence as Record<string, unknown>).limits as Record<string, unknown>)
        .seat_count,
    ).toBeNull()
  })

  it('formats storage sizes and falls back safely for invalid theme colors', () => {
    expect(formatBytesReadable('10737418240')).toBe('10,00 GiB')
    expect(formatBytesReadable('512')).toBe('512 B')
    expect(formatBytesReadable('')).toBe('')
    expect(safeThemeColor('#ABCDEF')).toBe('#abcdef')
    expect(safeThemeColor('not-a-color')).toBe(brandColorPresets[0].value)
  })
})

describe('AdminCustomer guided wizard component', () => {
  it('navigates all 5 wizard steps with real Nuxt UI v4 components, syncs JSON mode, inspects, and saves', async () => {
    const scaffold = createCustomerDraftScaffold('Beispiel Akademie GmbH')
    const { ctx, rpc } = makeAdminCtx({
      setup: { revision: 2, settings: scaffold },
    })

    const wrapper = mount(AdminCustomer, { props: { ctx } })
    await flushPromises()

    const companySelect = wrapper.findComponent({ name: 'Select' })
    expect(companySelect.exists()).toBe(true)
    companySelect.vm.$emit('update:modelValue', companyId)
    await flushPromises()

    expect(wrapper.text()).toContain('Revision 2')
    expect(wrapper.find('#wl-brand-name').exists()).toBe(true)

    // Step 1 edit brand name
    await wrapper.find('#wl-brand-name').setValue('Aktualisierte Akademie')
    await flushPromises()

    // Navigate sequentially through steps 2..5 using Weiter button
    await findButton(wrapper, 'Weiter')!.trigger('click')
    await flushPromises()
    expect(wrapper.find('#wl-origin').exists()).toBe(true)
    expect(wrapper.text()).toContain('academy_customer_setup')

    await findButton(wrapper, 'Weiter')!.trigger('click')
    await flushPromises()
    expect(wrapper.find('#wl-assets-ref').exists()).toBe(true)
    expect(wrapper.text()).toContain('approved_assets_reference')

    await findButton(wrapper, 'Weiter')!.trigger('click')
    await flushPromises()
    expect(wrapper.find('#wl-admin-email').exists()).toBe(true)
    expect(wrapper.text()).toContain('10,00 GiB')

    await findButton(wrapper, 'Weiter')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Aktualisierte Akademie')
    expect(wrapper.text()).toContain('Payload-Größe')
    expect(wrapper.text()).toContain('Sichere Größe')

    // Toggle Expert JSON mode via real USwitch button
    const expertSwitch = wrapper.find('[role="switch"]')
    expect(expertSwitch.exists()).toBe(true)
    await expertSwitch.trigger('click')
    await flushPromises()

    const textarea = wrapper.find('#wl-json-draft')
    expect(textarea.exists()).toBe(true)
    expect((textarea.element as HTMLTextAreaElement).value).toContain('Aktualisierte Akademie')

    // Inject broken JSON, toggle back to wizard -> warns without losing draft
    await textarea.setValue('{"broken":')
    await flushPromises()
    await wrapper.find('[role="switch"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('JSON kann nicht im Assistenten angezeigt werden')

    // Re-open expert mode via recovery button and restore valid JSON
    await findButton(wrapper, 'Im Expertenmodus beheben')!.trigger('click')
    await flushPromises()
    await wrapper.find('#wl-json-draft').setValue(JSON.stringify(scaffold, null, 2))
    await flushPromises()

    // Inspect -> confirmation summary -> confirm save with exact expected revision
    await findButton(wrapper, 'Entwurf prüfen')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Bereit zur Bestätigung')

    await findButton(wrapper, 'Entwurf bestätigen')!.trigger('click')
    await flushPromises()

    expect(rpc).toHaveBeenCalledWith(
      'academy_customer_setup',
      expect.objectContaining({
        p_organisation_id: companyId,
        p_expected_revision: 2,
      }),
    )
    expect(wrapper.text()).toContain('Entwurf gespeichert.')
    wrapper.unmount()
  })

  it('shows starter state for empty company setup, inserts scaffold, and surfaces revision conflicts', async () => {
    const { ctx } = makeAdminCtx({
      setup: { revision: 0, settings: null },
      saveReply: { revision: 5, settings: createCustomerDraftScaffold('Beispiel Akademie GmbH') },
    })

    const wrapper = mount(AdminCustomer, { props: { ctx } })
    await flushPromises()
    wrapper.findComponent({ name: 'Select' }).vm.$emit('update:modelValue', companyId)
    await flushPromises()

    expect(wrapper.text()).toContain('Revision 0')
    expect(wrapper.text()).toContain('Noch kein Einrichtungsentwurf vorhanden')

    await findButton(wrapper, 'Mit Vorlage starten')!.trigger('click')
    await flushPromises()
    expect(wrapper.find('#wl-brand-name').exists()).toBe(true)

    await findButton(wrapper, 'Entwurf prüfen')!.trigger('click')
    await flushPromises()
    await findButton(wrapper, 'Entwurf bestätigen')!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('REVISION_CHANGED')
    wrapper.unmount()
  })

  it('keeps all owned Vue SFCs within 400 LOC and free of raw hex literals, styles, and raw HTML controls', () => {
    const ownedVueFiles = [
      '../app/components/templates/AdminCustomer.vue',
      '../app/components/organisms/AdminCustomerBrandStep.vue',
      '../app/components/organisms/AdminCustomerTargetStep.vue',
      '../app/components/organisms/AdminCustomerAssetsStep.vue',
      '../app/components/organisms/AdminCustomerSupportStep.vue',
      '../app/components/organisms/AdminCustomerReviewStep.vue',
      '../app/components/organisms/AdminCustomerExpertPanel.vue',
    ]
    for (const relPath of ownedVueFiles) {
      const content = readFileSync(resolve(__dirname, relPath), 'utf8')
      const lines = content.replace(/\n$/, '').split('\n').length
      expect(lines, `${relPath} line count`).toBeLessThanOrEqual(400)
      expect(content, `${relPath} hex/style`).not.toMatch(
        /#[\da-f]{3,8}\b|\b(?:rgb|hsl|oklch)a?\(|<style\b|\s:?[sS]tyle=/,
      )
      expect(content, `${relPath} raw controls`).not.toMatch(
        /<(?:button|textarea|input|select|dialog|table|hr|details)\b/,
      )
    }
  })
})
