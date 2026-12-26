import { test, expect } from '@playwright/test'
test('sign in, navigation, scoped appointments and inspector', async ({ page }, info) => {
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  const id = '86027c97-4536-4518-878d-37aaf37a3c30'
  const user = {
    id,
    email: 'test@example.invalid',
    app_metadata: {},
    user_metadata: {},
    aud: 'authenticated',
    role: 'authenticated',
    factors: [],
  }
  const encode = (o: object) => Buffer.from(JSON.stringify(o)).toString('base64url')
  const token = [
    encode({ alg: 'HS256', typ: 'JWT' }),
    encode({ sub: id, exp: Math.floor(Date.now() / 1000) + 3600, aal: 'aal1', role: 'authenticated' }),
    encode({ fixture: true }),
  ].join('.')
  let releaseEvents!: () => void
  const eventsReady = new Promise<void>((resolve) => {
    releaseEvents = resolve
  })
  await page.route('**/backend/**', async (route) => {
    const path = new URL(route.request().url()).pathname.split('/').pop()
    if (path === 'announcements')
      return route.fulfill({
        json: { items: [], as_of: new Date().toISOString(), has_more: false, next_cursor: null },
      })
    if (path === 'installation_capabilities')
      return route.fulfill({ json: { edition: 'internal', lms_available: true } })
    if (path === 'academy_public_branding' || path === 'academy_public_logo' || path === 'profile_avatar')
      return route.fulfill({ json: null })
    if (path === 'get_my_calendar_color_preferences')
      return route.fulfill({
        json: {
          version: 0,
          personal_event_color: '#DCE9F8',
          assignment_event_color: '#DCE9F8',
          customer_event_color: '#DCE9F8',
        },
      })
    if (path === 'dashboard_preferences')
      return route.fulfill({
        json: {
          widget_order: ['teaching_day', 'activity', 'contracts', 'files', 'followups'],
          hidden_widgets: [],
          version: 0,
        },
      })
    if (path === 'ui_preferences')
      return route.fulfill({
        json: { theme: 'system', language: 'de', sidebar_collapsed: false, version: 0 },
      })
    if (path === 'notification_inbox')
      return route.fulfill({
        json: {
          items: [],
          unread_count: 0,
          as_of: new Date().toISOString(),
          quiet_active: false,
          attention_count: 0,
        },
      })
    if (path === 'session_directory' && route.request().postDataJSON().p_lookup === 'roles')
      return route.fulfill({ json: [] })
    if (path === 'session_directory' && route.request().postDataJSON().p_lookup === 'profile')
      return route.fulfill({
        json: {
          id,
          active: true,
          display_name: 'Test',
          luminovia_user_id: null,
          bio_de: null,
          bio_en: null,
          phone: null,
          time_zone: 'Europe/Berlin',
        },
      })
    if (path === 'calendar_course_runs')
      return route.fulfill({
        json: {
          items: [
            {
              id,
              course_templates: { title: 'Vue Grundlagen' },
              course_sessions: [
                {
                  id: 'f0b22d52-44fb-4385-8e06-da7510b78647',
                  starts_at: new Date().toISOString(),
                  ends_at: new Date(Date.now() + 3600000).toISOString(),
                },
              ],
            },
          ],
          next_after: null,
        },
      })
    if (path === 'global_calendar_events') await eventsReady
    if (path === 'global_calendar_events')
      return route.fulfill({ json: { items: [], has_more: false, next_cursor: null } })
    if (path === 'events')
      return route.fulfill({ status: 200, contentType: 'text/event-stream', body: ': ok\n\n' })
    if (path === 'course_library') return route.fulfill({ json: [] })
    if (path === 'portal_bootstrap')
      return route.fulfill({
        json: {
          access: true,
          permissions: ['courses.manage'],
          capabilities: { edition: 'internal', lms_available: true },
          directory: [],
          preferences: {
            widget_order: ['teaching_day', 'activity', 'contracts', 'files', 'followups'],
            hidden_widgets: [],
            version: 0,
          },
          avatar: null,
        },
      })
    const json =
      path === 'human-login'
        ? { access_token: token, refresh_token: 'isolated' }
        : path === 'user'
          ? user
          : path === 'portal_access'
            ? true
            : path === 'get_my_permissions'
              ? ['courses.manage']
              : path === 'personal_calendar_window'
                ? {
                    items:
                      route.request().postDataJSON().p_kind === 'personal'
                        ? [
                            {
                              id,
                              user_id: id,
                              starts_at: new Date().toISOString(),
                              ends_at: new Date(Date.now() + 3600000).toISOString(),
                              title: 'Wochenplanung',
                              description: 'Testtermin',
                            },
                          ]
                        : [],
                    has_more: false,
                  }
                : null
    if (json === null) errors.push('Unexpected request ' + path)
    await route.fulfill({ json })
  })
  await page.goto('/login')
  await page.getByLabel('E-Mail-Adresse').fill(user.email)
  await page.locator('#password').fill('Test-only-passphrase')
  await page.getByRole('button', { name: 'Anmelden', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible({ timeout: 15000 })
  expect(await page.locator('html').evaluate((e) => e.classList.contains('dark'))).toBe(
    info.project.name.startsWith('dark'),
  )
  const mobile = info.project.name.endsWith('390')
  if (mobile) {
    await page.getByRole('button', { name: 'Navigation öffnen' }).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    await page.getByRole('button', { name: 'Schließen' }).click()
    await page.getByRole('button', { name: 'Navigation öffnen' }).click()
  }
  await page.getByRole('link', { name: 'Kalender', exact: true }).click()
  await expect(page).toHaveURL(/\/calendar(?:$|\?)/)
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Kurse & Veranstaltungen' })).toBeVisible()
  await page.getByRole('button', { name: /Privat.*Wochenplanung/ }).click()
  await expect(page.getByText('Testtermin')).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.screenshot({ path: info.outputPath('calendar.png') })
  await page.getByRole('button', { name: 'Schließen' }).click()
  await expect(page.getByText('Testtermin')).toHaveCount(0)
  await page.getByRole('button', { name: 'Kurse & Veranstaltungen' }).click()
  await expect(page.getByRole('link', { name: /Vue Grundlagen/ })).toHaveAttribute(
    'href',
    '/courses?run=' + id + '&view=course',
  )
  await expect(page.getByText('Weitere Termine werden geladen …')).toBeVisible()
  releaseEvents()
  await expect(page.getByText('Weitere Termine werden geladen …')).toHaveCount(0)
  await expect(page.getByRole('button', { name: /Wochenplanung/ })).toHaveCount(0)
  await page.getByRole('button', { name: 'Meine Termine' }).click()
  await expect(page.getByRole('button', { name: /Privat.*Wochenplanung/ })).toBeVisible()
  expect(errors).toEqual([])
})
