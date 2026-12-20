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
  await page.route('**/backend/**', async (route) => {
    const path = new URL(route.request().url()).pathname.split('/').pop()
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
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.getByRole('button', { name: /Wochenplanung/ }).click()
  await expect(page.getByText('Testtermin')).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.screenshot({ path: info.outputPath('calendar.png') })
  await page.getByRole('button', { name: 'Schließen' }).click()
  await expect(page.getByText('Testtermin')).toHaveCount(0)
  expect(errors).toEqual([])
})
