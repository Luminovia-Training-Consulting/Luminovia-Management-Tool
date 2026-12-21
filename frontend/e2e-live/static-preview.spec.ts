import { expect, test, type Page } from '@playwright/test'

function adminCredentials() {
  const liveEmail = process.env.LV_LIVE_ADMIN_EMAIL?.trim()
  const livePassword = process.env.LV_LIVE_ADMIN_PASSWORD?.trim()
  if (liveEmail && livePassword) {
    return { email: liveEmail, password: livePassword }
  }
  const fallbackPassword = process.env.E2E_PASSWORD?.trim()
  if (fallbackPassword) {
    return {
      email: liveEmail || process.env.E2E_ADMIN_EMAIL?.trim() || 'admin@example.invalid',
      password: livePassword || fallbackPassword,
    }
  }
  throw new Error(
    'Missing required credentials for static-preview admin test. Set LV_LIVE_ADMIN_EMAIL and LV_LIVE_ADMIN_PASSWORD (or E2E_PASSWORD).',
  )
}

function trackStaticSession(page: Page) {
  const pageErrors: string[] = []
  const serverErrors: string[] = []
  const assetStatuses = new Map<string, number>()

  page.on('pageerror', (error) => {
    pageErrors.push(error.message)
  })
  page.on('response', (response) => {
    const status = response.status()
    if (status >= 500) {
      serverErrors.push(`${status} ${response.request().method()} ${response.url()}`)
    }
    const path = new URL(response.url()).pathname
    if (path === '/theme.js' || path.startsWith('/assets/')) {
      assetStatuses.set(path, status)
    }
  })

  return {
    assetStatuses,
    assertClean() {
      expect(pageErrors, 'unexpected pageerror events').toEqual([])
      expect(serverErrors, 'unexpected HTTP >= 500 responses').toEqual([])
    },
  }
}

test('static preview serves assets, authenticates admin, reloads cleanly, and keeps private APIs out of caches', async ({
  page,
  request,
}) => {
  const tracker = trackStaticSession(page)

  const loginResponse = await page.goto('/login', { waitUntil: 'networkidle' })
  expect(loginResponse?.status(), 'HTTP status for /login').toBe(200)
  await expect(page.getByLabel('E-Mail-Adresse')).toBeVisible()

  expect(tracker.assetStatuses.get('/theme.js'), '/theme.js HTTP status').toBe(200)
  const jsAssets = [...tracker.assetStatuses.entries()].filter(([path]) => path.endsWith('.js'))
  const cssAssets = [...tracker.assetStatuses.entries()].filter(([path]) => path.endsWith('.css'))
  expect(jsAssets.some(([path, status]) => path.startsWith('/assets/') && status === 200)).toBe(true)
  expect(cssAssets.some(([path, status]) => path.startsWith('/assets/') && status === 200)).toBe(true)

  for (const staticPath of ['/push-sw.js', '/icons/icon-192.png', '/brand/luminovia-logo-full.webp']) {
    const response = await request.get(staticPath)
    expect(response.status(), `HTTP status for ${staticPath}`).toBe(200)
  }

  const { email, password } = adminCredentials()
  await page.getByLabel('E-Mail-Adresse').fill(email)
  await page.locator('#password').fill(password)
  await page.getByRole('button', { name: 'Anmelden', exact: true }).click()
  await expect(page).not.toHaveURL(/\/login(?:[?#]|$)/, { timeout: 15_000 })
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible({ timeout: 15_000 })

  const reloadResponse = await page.goto('/', { waitUntil: 'domcontentloaded' })
  expect(reloadResponse?.status(), 'HTTP status for /').toBe(200)
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible({ timeout: 15_000 })

  const cachedPrivateUrls = await page.evaluate(async () => {
    if (!('caches' in window)) return []
    const hits: string[] = []
    for (const cacheName of await window.caches.keys()) {
      const cache = await window.caches.open(cacheName)
      for (const cachedRequest of await cache.keys()) {
        const path = new URL(cachedRequest.url).pathname
        if (path.includes('/rest/v1/') || path.includes('/functions/v1/')) {
          hits.push(cachedRequest.url)
        }
      }
    }
    return hits
  })
  expect(cachedPrivateUrls, 'private API responses must not be cached').toEqual([])

  tracker.assertClean()
})
