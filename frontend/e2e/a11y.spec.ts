import AxeBuilder from '@axe-core/playwright'
import { expect, test, type Page } from '@playwright/test'
import { actor, signIn } from './isolated-login'

type ThemeMode = 'light' | 'dark'

const BLOCKED_EXTERNAL_HOSTS = new Set([
  'api.iconify.design',
  'api2.iconify.design',
  'fonts.googleapis.com',
  'fonts.gstatic.com',
  'cdn.jsdelivr.net',
])

const AUTH_PERMISSIONS = [
  'courses.manage',
  'jobs.manage',
  'finance.manage',
  'audit.activity.read',
  'mail.settings.manage',
  'organisations.manage',
  'users.manage',
]

const AUTHENTICATED_ROUTES = ['/', '/courses', '/calendar', '/jobs', '/finance', '/admin'] as const

function trackBlockedRequests(page: Page): string[] {
  const blocked: string[] = []
  page.on('request', (request) => {
    const rawUrl = request.url()
    if (!rawUrl.startsWith('http://') && !rawUrl.startsWith('https://')) return
    const host = new URL(rawUrl).hostname.toLowerCase()
    if (BLOCKED_EXTERNAL_HOSTS.has(host)) blocked.push(rawUrl)
  })
  return blocked
}

async function applyThemeMode(page: Page, mode: ThemeMode): Promise<void> {
  await page.emulateMedia({ colorScheme: mode })
  await page.addInitScript((theme) => {
    localStorage.setItem('luminovia.theme', theme)
  }, mode)
}

async function assertThemeApplied(page: Page, mode: ThemeMode): Promise<void> {
  if (mode === 'dark') {
    await expect(page.locator('html')).toHaveClass(/dark/)
  } else {
    await expect(page.locator('html')).not.toHaveClass(/dark/)
  }
}

async function assertWcagAA(page: Page, routeLabel: string, mode: ThemeMode): Promise<void> {
  const results = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze()
  const blocking = results.violations.filter(
    (violation) => violation.impact === 'critical' || violation.impact === 'serious',
  )
  const details = blocking
    .map((violation) => {
      const targets = violation.nodes
        .slice(0, 3)
        .map((node) => node.target.join(' '))
        .join(', ')
      const header = `[${violation.impact}] ${violation.id}: ${violation.help}`
      return `- ${header} (${violation.nodes.length} node(s): ${targets})`
    })
    .join('\n')
  expect(blocking, `${routeLabel} (${mode}) has critical/serious a11y violations:\n${details}`).toEqual([])
}

async function installA11yBackendMocks(page: Page, mode: ThemeMode): Promise<void> {
  const now = new Date().toISOString()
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

  await page.route('**/backend/**', (route) => {
    const request = route.request()
    const path = new URL(request.url()).pathname.split('/').pop() ?? ''
    const reply = (json: unknown) => route.fulfill({ json })

    switch (path) {
      case 'human-login':
      case 'user':
      case 'portal_access':
      case 'get_my_permissions':
        return route.fallback()
      case 'ui_preferences':
        return reply({ theme: mode, language: 'de', sidebar_collapsed: false, version: 0 })
      case 'session_directory': {
        const lookup = request.postDataJSON?.()?.p_lookup
        if (lookup === 'roles') return reply(['admin', 'lecturer'])
        if (lookup === 'profile') return reply(profile)
        return reply([])
      }
      case 'personal_calendar_window':
      case 'global_calendar_events':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'calendar_course_runs':
        return reply({ items: [], next_after: null })
      case 'get_my_calendar_color_preferences':
        return reply({
          version: 0,
          personal_event_color: '#DCE9F8',
          assignment_event_color: '#DCE9F8',
          customer_event_color: '#DCE9F8',
        })
      case 'dashboard_preferences':
        return reply({
          widget_order: ['teaching_day', 'activity', 'contracts', 'files', 'followups'],
          hidden_widgets: [],
          version: 0,
        })
      case 'job_dashboard':
        return reply({
          open_count: 0,
          assignment_count: 0,
          next_session_count: 0,
          matching: false,
          suggestions: [],
          next_assignments: [],
          management: { drafts: 0, expired: 0, upcoming: 0 },
          as_of: now,
        })
      case 'teaching_day':
        return reply({ day: now.slice(0, 10), time_zone: 'Europe/Berlin', sessions: [] })
      case 'dashboard_next_course_preparation':
        return reply(null)
      case 'course_library': {
        const body = request.postData() ? request.postDataJSON() : null
        if (body?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        return reply([])
      }
      case 'course_card_readiness':
      case 'saved_job_views':
      case 'finance_earnings_snapshot':
      case 'invoice_series_records':
      case 'organisation_directory':
        return reply([])
      case 'job_discovery':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'commercial_access':
        return reply({ can_manage_finance: true, can_submit_invoice: true })
      case 'invoice_history':
        return reply({ items: [], next_cursor: null })
      case 'invoice_history_overview':
        return reply({ totals: [], months: [] })
      case 'access':
        return reply({ can_admin: true, kinds: [] })
      case 'operations':
        return reply({ items: [] })
      case 'announcements':
        return reply({ items: [], as_of: now, has_more: false, next_cursor: null })
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'academy_public_branding':
      case 'academy_public_logo':
      case 'profile_avatar':
        return reply(null)
      case 'notification_inbox':
        return reply({
          items: [],
          unread_count: 0,
          as_of: now,
          quiet_active: false,
          attention_count: 0,
        })
      default:
        return route.fallback()
    }
  })
}

for (const mode of ['light', 'dark'] as const) {
  test(`public /login passes WCAG 2 AA without external CDN requests (${mode})`, async ({ page }) => {
    const blockedRequests = trackBlockedRequests(page)
    await applyThemeMode(page, mode)
    await page.route('**/backend/**', (route) => {
      const path = new URL(route.request().url()).pathname.split('/').pop() ?? ''
      if (path === 'installation_capabilities') {
        return route.fulfill({ json: { edition: 'internal', lms_available: true } })
      }
      return route.fulfill({ json: null })
    })

    await page.goto('/login')
    await expect(page.getByLabel('E-Mail-Adresse')).toBeVisible()
    await assertThemeApplied(page, mode)
    await assertWcagAA(page, '/login', mode)
    expect(blockedRequests, `Blocked external requests detected: ${blockedRequests.join(', ')}`).toEqual([])
  })

  test(`authenticated routes pass WCAG 2 AA without external CDN requests (${mode})`, async ({ page }) => {
    test.setTimeout(120_000)
    const blockedRequests = trackBlockedRequests(page)
    await applyThemeMode(page, mode)
    await signIn(page, AUTH_PERMISSIONS)
    await installA11yBackendMocks(page, mode)

    for (const route of AUTHENTICATED_ROUTES) {
      await page.goto(route)
      await expect(page.getByRole('main')).toBeVisible()
      await page.waitForLoadState('networkidle')
      await assertThemeApplied(page, mode)
      await assertWcagAA(page, route, mode)
    }

    expect(blockedRequests, `Blocked external requests detected: ${blockedRequests.join(', ')}`).toEqual([])
  })
}
