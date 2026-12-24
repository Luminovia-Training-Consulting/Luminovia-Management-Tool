import { expect, type Page } from '@playwright/test'

export type RoleKey = 'admin' | 'management' | 'lecturer' | 'company' | 'participant'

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

export function roleCredentials(role: RoleKey) {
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

export function optionalEnv(name: string) {
  const value = process.env[name]?.trim()
  return value ? value : undefined
}

export function trackErrors(page: Page) {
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

export async function visitRoute(page: Page, path: string) {
  const response = await page.goto(path, { waitUntil: 'domcontentloaded' })
  if (response) {
    expect(response.status(), `HTTP status for ${path}`).toBeLessThan(400)
  }
  return response
}

export async function loginAs(page: Page, role: RoleKey) {
  const { email, password } = roleCredentials(role)
  await visitRoute(page, '/login')
  await page.getByLabel('E-Mail-Adresse').fill(email)
  await page.locator('#password').fill(password)
  await page.getByRole('button', { name: 'Anmelden', exact: true }).click()
  await expect(page).not.toHaveURL(/\/login(?:[?#]|$)/, { timeout: 15_000 })
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible({ timeout: 15_000 })
}
