import { expect, test, type Page } from '@playwright/test'

type RoleKey = 'admin' | 'management' | 'lecturer' | 'company' | 'participant'

const roleEnvVars: Record<RoleKey, { email: string; password: string }> = {
  admin: {
    email: 'LV_LIVE_ADMIN_EMAIL',
    password: 'LV_LIVE_ADMIN_PASSWORD',
  },
  management: {
    email: 'LV_LIVE_MANAGEMENT_EMAIL',
    password: 'LV_LIVE_MANAGEMENT_PASSWORD',
  },
  lecturer: {
    email: 'LV_LIVE_LECTURER_EMAIL',
    password: 'LV_LIVE_LECTURER_PASSWORD',
  },
  company: {
    email: 'LV_LIVE_COMPANY_EMAIL',
    password: 'LV_LIVE_COMPANY_PASSWORD',
  },
  participant: {
    email: 'LV_LIVE_PARTICIPANT_EMAIL',
    password: 'LV_LIVE_PARTICIPANT_PASSWORD',
  },
}

const roleDefaults: Record<RoleKey, { emailEnv: string; defaultEmail: string }> = {
  admin: { emailEnv: 'E2E_ADMIN_EMAIL', defaultEmail: 'admin@example.invalid' },
  management: { emailEnv: 'E2E_MANAGEMENT_EMAIL', defaultEmail: 'carina@example.invalid' },
  lecturer: { emailEnv: 'E2E_LECTURER_EMAIL', defaultEmail: 'lecturer01@example.invalid' },
  company: { emailEnv: 'E2E_COMPANY_EMAIL', defaultEmail: 'client@example.invalid' },
  participant: { emailEnv: 'E2E_PARTICIPANT_EMAIL', defaultEmail: 'participant@example.invalid' },
}

function roleCredentials(role: RoleKey) {
  const vars = roleEnvVars[role]
  const liveEmail = process.env[vars.email]?.trim()
  const livePassword = process.env[vars.password]?.trim()
  if (liveEmail && livePassword) {
    return { email: liveEmail, password: livePassword }
  }
  const fallbackPassword = process.env.E2E_PASSWORD?.trim()
  if (fallbackPassword) {
    const fallback = roleDefaults[role]
    return {
      email: liveEmail || process.env[fallback.emailEnv]?.trim() || fallback.defaultEmail,
      password: livePassword || fallbackPassword,
    }
  }
  const missing = [vars.email, vars.password].filter((name) => !process.env[name]?.trim())
  throw new Error(
    `Missing required credentials for live "${role}" test. Set environment variable(s): ${missing.join(', ')} (or E2E_PASSWORD)`,
  )
}

function optionalEnv(name: string) {
  const value = process.env[name]?.trim()
  return value ? value : undefined
}

function trackErrors(page: Page) {
  const pageErrors: string[] = []
  const serverErrors: string[] = []
  page.on('pageerror', (error) => {
    pageErrors.push(error.message)
  })
  page.on('response', (response) => {
    if (response.status() >= 500) {
      serverErrors.push(`${response.status()} ${response.request().method()} ${response.url()}`)
    }
  })
  return {
    assertClean() {
      expect(pageErrors, 'unexpected pageerror events').toEqual([])
      expect(serverErrors, 'unexpected HTTP >= 500 responses').toEqual([])
    },
  }
}

async function visitRoute(page: Page, path: string) {
  const response = await page.goto(path, { waitUntil: 'domcontentloaded' })
  if (response) {
    expect(response.status(), `HTTP status for ${path}`).toBeLessThan(400)
  }
  return response
}

async function loginAs(page: Page, role: RoleKey) {
  const { email, password } = roleCredentials(role)
  await visitRoute(page, '/login')
  await page.getByLabel('E-Mail-Adresse').fill(email)
  await page.locator('#password').fill(password)
  await page.getByRole('button', { name: 'Anmelden', exact: true }).click()
  await expect(page).not.toHaveURL(/\/login(?:[?#]|$)/, { timeout: 15_000 })
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible({ timeout: 15_000 })
}

test('admin can load core portal, finance, file, help and lecturer-block routes', async ({ page }) => {
  const tracker = trackErrors(page)
  const cbwOrgName = optionalEnv('LV_LIVE_CBW_ORG_NAME')

  await loginAs(page, 'admin')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/courses')
  await expect(page.getByRole('heading', { name: 'Kursübersicht' })).toBeVisible()

  await visitRoute(page, '/templates')
  await expect(page.getByRole('heading', { name: 'Kursvorlagen' })).toBeVisible()

  await visitRoute(page, '/admin/lecturer-blocks')
  await expect(page.getByRole('heading', { name: 'Dozentensperren', level: 2 })).toBeVisible()
  await expect(page.getByText('Der Dienst ist nicht erreichbar')).toHaveCount(0)
  if (cbwOrgName) {
    await expect(page.getByLabel('Unternehmen').locator('option', { hasText: cbwOrgName })).toHaveCount(1)
  }

  if (cbwOrgName) {
    await visitRoute(page, '/admin/clients')
    await page.getByLabel('Geladene Unternehmen durchsuchen').fill(cbwOrgName)
    await page.getByRole('button', { name: cbwOrgName }).first().click()
    await expect(page.getByRole('heading', { name: 'Lehrkräfte' })).toBeVisible()
  }

  await visitRoute(page, '/admin/finance')
  await expect(page.getByRole('heading', { name: /Alle Rechnungen|Rechnungsbuch/ })).toBeVisible()

  await visitRoute(page, '/admin/finance/incoming')
  await expect(page.getByRole('heading', { name: 'Eingangsprüfung' })).toBeVisible()

  await visitRoute(page, '/admin/finance/exports')
  await expect(page.getByRole('heading', { name: 'Rechnungen exportieren' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Finanzauswertung exportieren' })).toBeVisible()

  await visitRoute(page, '/files')
  await expect(page.getByRole('heading', { name: 'Dateibibliothek' })).toBeVisible()

  await visitRoute(page, '/assistance')
  await expect(page.getByRole('heading', { name: 'Hilfe & Support' })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/ })).toBeVisible()

  tracker.assertClean()
})

test('management can load dashboard, calendar, courses, lecturer-blocks, finance and help', async ({
  page,
}) => {
  const tracker = trackErrors(page)

  await loginAs(page, 'management')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/courses')
  await expect(page.getByRole('heading', { name: 'Kursübersicht' })).toBeVisible()

  await visitRoute(page, '/admin/lecturer-blocks')
  await expect(page.getByRole('heading', { name: 'Dozentensperren', level: 2 })).toBeVisible()
  await expect(page.getByText('Der Dienst ist nicht erreichbar')).toHaveCount(0)

  await visitRoute(page, '/admin/finance')
  await expect(page.getByRole('heading', { name: /Alle Rechnungen|Rechnungsbuch/ })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/ })).toBeVisible()

  tracker.assertClean()
})

test('lecturer can load personal finance, invoice form and non-staff help topics only', async ({ page }) => {
  const tracker = trackErrors(page)

  await loginAs(page, 'lecturer')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()
  const isDesktop = (page.viewportSize()?.width ?? 1440) >= 1024
  if (isDesktop) {
    await expect(page.locator('#desktop-navigation a[href="/admin"]')).toHaveCount(0)
  } else {
    await page.locator('#mobile-navigation-trigger').click()
    const mobileNav = page.getByRole('dialog')
    await expect(mobileNav).toBeVisible()
    await expect(mobileNav.locator('a[href="/admin"]')).toHaveCount(0)
    await page.keyboard.press('Escape')
    await expect(mobileNav).toBeHidden()
  }

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/finance')
  await expect(page.getByRole('heading', { name: 'Meine Rechnungen' })).toBeVisible()

  await visitRoute(page, '/finance?invoice=new')
  await expect(page.getByRole('heading', { name: 'Rechnung einreichen' })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/ })).toBeVisible()
  const helpNav = page.locator('nav[aria-label="Hilfethemen"]')
  await expect(helpNav.getByRole('link', { name: 'Dashboard' })).toBeVisible()
  await expect(helpNav.locator('a[href*="topic=admin"]')).toHaveCount(0)

  await visitRoute(page, '/help?topic=admin')
  await expect(page.getByText(/Diese Anleitung gibt es nicht/)).toBeVisible()

  tracker.assertClean()
})

test('company can load dashboard, calendar, courses, client finance and help', async ({ page }) => {
  const tracker = trackErrors(page)

  await loginAs(page, 'company')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/courses')
  await expect(page.getByRole('heading', { name: 'Kursübersicht' })).toBeVisible()

  await visitRoute(page, '/client/finance')
  await expect(page.getByRole('heading', { name: 'Rechnungsbuch' })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/ })).toBeVisible()

  tracker.assertClean()
})

test('participant can load dashboard, calendar, lms and help', async ({ page }) => {
  const tracker = trackErrors(page)
  const courseId = optionalEnv('LV_LIVE_COURSE_ID')
  const assignmentId = optionalEnv('LV_LIVE_ASSIGNMENT_ID')

  await loginAs(page, 'participant')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/lms')
  await expect(page.getByRole('heading', { name: 'Mein Lernbereich' })).toBeVisible()

  if (courseId) {
    await visitRoute(page, `/lms?run=${encodeURIComponent(courseId)}`)
    await expect(page.getByRole('heading', { name: 'Mein Lernbereich' })).toBeVisible()
    await expect(page.locator('nav[aria-label="Lernbereich"]')).toBeVisible()
    await expect(page.getByText('Kein Zugriff')).toHaveCount(0)

    if (assignmentId) {
      await visitRoute(
        page,
        `/lms?run=${encodeURIComponent(courseId)}&assignment=${encodeURIComponent(assignmentId)}`,
      )
      await expect(page.getByRole('heading', { name: 'Mein Lernbereich' })).toBeVisible()
      await expect(page.locator('nav[aria-label="Lernbereich"]')).toBeVisible()
      await expect(page.getByText('Kein Zugriff')).toHaveCount(0)
    }
  }

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/ })).toBeVisible()

  tracker.assertClean()
})
