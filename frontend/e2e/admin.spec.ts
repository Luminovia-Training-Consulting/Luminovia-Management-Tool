import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('role-limited administration hub, audit filters, mail diagnostics and LMS review', async ({ page }) => {
  const unexpected: string[] = []
  const searches: string[] = []
  const profile = {
    id: actor,
    active: true,
    display_name: 'Admin',
    luminovia_user_id: null,
    bio_de: null,
    bio_en: null,
    phone: null,
    time_zone: 'Europe/Berlin',
  }
  const transport = {
    enabled: true,
    host: 'mail.example.invalid',
    port: 465,
    credentials_configured: true,
    security: 'implicit_tls',
    last_test: null,
  }
  page.on('pageerror', (error) => unexpected.push(error.message))
  await page.route('**/backend/**', (route) => {
    const request = route.request()
    const path = new URL(request.url()).pathname.split('/').pop()!
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'session_directory':
        return reply(request.postDataJSON().p_lookup === 'roles' ? ['admin'] : profile)
      case 'admin_audit_events': {
        const args = request.postDataJSON()
        searches.push(args.p_search)
        return reply({
          from: args.p_from,
          to: args.p_to,
          items: [
            {
              id: actor,
              created_at: args.p_from,
              action: 'person.changed',
              actor_name: 'Testkonto',
              resource_id: actor,
            },
          ],
          actions: ['person.changed'],
          has_more: false,
          next_cursor: null,
        })
      }
      case 'platform_lms_settings':
        return reply({ enabled: true, version: 4 })
      case 'get_mail_configuration':
        return reply({ version: 2, smtp: transport, imap: transport })
      case 'mail-admin':
        if (request.method() === 'GET') return reply({ relay_configured: true, invitations_enabled: true })
        break
      case 'mail_delivery_failures':
        return reply([])
      case 'academy_public_branding':
        return reply({
          installation_id: actor,
          version: 5,
          name: 'Beispiel',
          short_name: 'B',
          theme_color: '#abcdef',
        })
      case 'organisation_directory':
        return reply([{ id: actor, name: 'Beispiel' }])
      case 'academy_customer_setup':
        if (!request.postDataJSON().p_settings) return reply({ revision: 0, settings: null })
        break
    }
    unexpected.push(path)
    return reply(null)
  })
  await signIn(page, ['audit.activity.read', 'mail.settings.manage', 'organisations.manage'])
  await page.route('**/backend/**/academy_public_branding*', (route) =>
    route.fulfill({
      json: { installation_id: actor, version: 5, name: 'Beispiel', short_name: 'B', theme_color: '#abcdef' },
    }),
  )
  await page.goto('/admin')
  await page.getByRole('main').getByRole('link', { name: 'Aktivitätsprotokoll' }).click()
  await expect(page.getByText('person.changed', { exact: true }).last()).toBeVisible()
  await page.getByLabel('Protokoll durchsuchen').fill('Testkonto')
  await page.getByRole('button', { name: 'Filter anwenden' }).click()
  await expect.poll(() => searches.at(-1)).toBe('Testkonto')
  await page.goto('/admin/mail')
  await expect(page.getByText(/Relay konfiguriert/)).toBeVisible()
  await page.getByRole('button', { name: 'Sofort prüfen' }).first().click()
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.goto('/admin/platform/lms')
  await page.getByRole('button', { name: 'LMS deaktivieren' }).click()
  await expect(page.getByText(/Bestehende Chats/)).toBeVisible()
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.goto('/admin/platform/branding')
  await expect(page.getByLabel('Name', { exact: true })).toHaveValue('Beispiel')
  await page.goto('/admin/white-label')
  await selectUiOption(page, page.getByRole('combobox'), 'Beispiel')
  await expect(page.getByText(/Revision 0/)).toBeVisible()
  await page.goto('/reset')
  await expect(page).toHaveURL(/\/admin$/)
  await expect(page.getByRole('main').getByRole('link', { name: 'Aktivitätsprotokoll' })).toBeVisible()
  await expect(page.getByRole('button', { name: /Zurücksetzen der Installation/ })).toHaveCount(0)
  expect(unexpected).toEqual([])
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
})
