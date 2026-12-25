import { describe, expect, it } from 'vitest'
import {
  navigation,
  footerNavigation,
  editionAllows,
  roleAllowsRoute,
  routeTitle,
  hubRoutes,
  parentRoute,
} from '../app/lib/navigation'
import type { Installation } from '../app/lib/installation'

const internal: Installation = { edition: 'internal', academy: false, lms: false, writable: true }
const academy: Installation = { edition: 'customer-managed', academy: true, lms: true, writable: false }
const pages = new Set([
  '/',
  '/jobs',
  '/learning',
  '/timetable',
  '/lms',
  '/courses',
  '/courses/exchange',
  '/admin',
  '/admin/platform',
  '/admin/audit',
  '/api',
  '/api/docs',
  '/api/swagger',
  '/profile',
  '/profile/contracts',
  '/files',
  '/settings',
])
const links = (flags: Installation, path: string, grants: string[] = [], roles?: string[]) =>
  navigation(flags, grants, pages, path, false, roles).flatMap((g) => g.items)

describe('Navigation and cross-edition isolation', () => {
  it('excludes missing screens and paused learning features, retaining core courses', () => {
    const list = links(internal, '/courses').map((link) => link.to)
    expect(list).toContain('/courses')
    for (const path of [
      '/admin',
      '/lms',
      '/delivery',
      '/learning',
      '/timetable',
      '/courses/exchange',
      '/profile',
      '/files',
      '/settings',
    ])
      expect(list).not.toContain(path)
  })
  it('picks the nearest parent without two active destinations', () => {
    const list = links(internal, '/courses/exchange', ['courses.manage'])
    expect(list.filter((link) => link.active).map((x) => x.to)).toEqual(['/courses'])
    expect(
      links(internal, '/admin/audit', ['audit.activity.read'])
        .filter((link) => link.active)
        .map((x) => x.to),
    ).toEqual(['/admin/platform'])
    expect(
      links(internal, '/api/docs', [], ['admin'])
        .filter((link) => link.active)
        .map((x) => x.to),
    ).toEqual(['/admin/platform'])
    expect(
      links(internal, '/api/swagger', [], ['owner'])
        .filter((link) => link.active)
        .map((x) => x.to),
    ).toEqual(['/admin/platform'])
    expect(parentRoute('/profile/contracts', navigation(internal, [], pages, '/profile/contracts'))).toEqual({
      to: '/profile',
      label: 'Mein Profil',
    })
    expect(parentRoute('/api/docs', navigation(internal, [], pages, '/api/docs', false, ['admin']))).toEqual({
      to: '/api',
      label: 'API',
    })
    expect(
      parentRoute('/api/swagger', navigation(internal, [], pages, '/api/swagger', false, ['owner'])),
    ).toEqual({
      to: '/api',
      label: 'API',
    })
    expect(parentRoute('/api', navigation(internal, [], pages, '/api', false, ['admin']))).toEqual({
      to: '/admin/platform',
      label: 'Plattform & E-Mail',
    })
    expect(
      parentRoute(
        '/admin/audit',
        navigation(internal, ['audit.read'], pages, '/admin/audit', false, ['admin']),
      ),
    ).toEqual({
      to: '/admin/platform',
      label: 'Plattform & E-Mail',
    })
    expect(parentRoute('/support/access', navigation(academy, [], pages, '/support/access', true))).toBeNull()
  })
  it('limits academy and internal routes independently of menu visibility', () => {
    expect(links(academy, '/learning', ['courses.manage', 'jobs.manage']).map((x) => x.to)).toEqual([
      '/learning',
      '/timetable',
      '/settings',
    ])
    for (const path of ['/courses/exchange', '/admin', '/jobs', '/finance', '/admin/finance'])
      expect(editionAllows(academy, path)).toBe(false)
    for (const path of ['/learning', '/timetable', '/settings', '/lms', '/courses'])
      expect(editionAllows(academy, path)).toBe(true)
    expect(editionAllows(internal, '/timetable')).toBe(false)
  })
})

it('requires a separate Academy decision to expose site administration', () => {
  const available = new Set(['/administration', '/support/access'])
  const items = (access: boolean) =>
    navigation(academy, ['users.manage'], available, '/administration', access).flatMap((g) =>
      g.items.map((i) => i.to),
    )
  expect(items(false)).toEqual([])
  expect(items(true)).toEqual(['/support/access', '/administration'])
})

it('pins Hilfe & Support in footer navigation for both internal and Academy editions', () => {
  const available = new Set(['/assistance', '/help', '/support', '/support/access'])
  expect(editionAllows(internal, '/assistance')).toBe(true)
  expect(editionAllows(internal, '/help')).toBe(true)
  expect(editionAllows(academy, '/assistance')).toBe(true)
  expect(editionAllows(academy, '/help')).toBe(true)
  expect(navigation(internal, [], available, '/assistance')).toEqual([])
  expect(navigation(academy, [], available, '/assistance')).toEqual([])
  expect(
    navigation(academy, [], available, '/assistance', true).flatMap((g) => g.items.map((i) => i.to)),
  ).toEqual(['/support/access'])
  expect(footerNavigation(internal, available, '/assistance')).toMatchObject([
    { to: '/assistance', label: 'Hilfe & Support', active: true },
  ])
  expect(footerNavigation(academy, available, '/assistance')).toMatchObject([
    { to: '/assistance', label: 'Hilfe & Support', active: true },
  ])
  expect(footerNavigation(internal, available, '/help')).toMatchObject([{ to: '/assistance', active: true }])
  expect(footerNavigation(internal, available, '/support/123')).toMatchObject([
    { to: '/assistance', active: true },
  ])
  expect(footerNavigation(academy, available, '/support/access')).toMatchObject([
    { to: '/assistance', active: false },
  ])
  expect(parentRoute('/help', [])).toEqual({ to: '/assistance', label: 'Hilfe & Support' })
  expect(parentRoute('/support', [])).toEqual({ to: '/assistance', label: 'Hilfe & Support' })
  expect(parentRoute('/support/123', [])).toEqual({ to: '/support', label: 'Meine Tickets' })
  expect(routeTitle('/assistance')).toBe('Hilfe & Support')
  expect(routeTitle('/help')).toBe('Hilfekatalog')
  expect(routeTitle('/support/access')).toBe('Supportzugriff')
  expect(routeTitle('/support/123')).toBe('Meine Tickets')
})

describe('Role-aware navigation and finance route resolution', () => {
  const internalLms: Installation = { edition: 'internal', academy: false, lms: true, writable: true }
  const fullPortal = new Set([
    '/',
    '/search',
    '/calendar',
    '/courses',
    '/templates',
    '/courses/exchange',
    '/jobs',
    '/orders',
    '/changes',
    '/files',
    '/chat',
    '/chats/forum',
    '/notifications',
    '/announcements',
    '/communication',
    '/readiness',
    '/lms',
    '/delivery',
    '/my-reviews',
    '/companies',
    '/people',
    '/topics',
    '/enquiries',
    '/finance',
    '/profile/contracts',
    '/profile',
    '/settings',
    '/assistance',
    '/help',
    '/support',
    '/admin',
    '/control-center',
    '/job-board',
    '/admin/accounts',
    '/admin/contracts',
    '/admin/audit',
    '/admin/mail',
    '/admin/platform',
    '/admin/platform/support',
    '/admin/white-label',
    '/admin/deletions',
    '/api',
    '/api/docs',
    '/api/swagger',
  ])

  it('allows /finance/analytics/learning variants in academy edition and hides /analytics/learning from pure participants', () => {
    expect(editionAllows(academy, '/finance/analytics/learning')).toBe(true)
    expect(editionAllows(academy, '/admin/finance/analytics/learning')).toBe(true)
    expect(editionAllows(academy, '/client/finance/analytics/learning')).toBe(true)
    const academyPages = new Set(['/learning', '/timetable', '/analytics/learning', '/settings'])
    expect(
      navigation(academy, [], academyPages, '/learning', false, ['participant']).flatMap((g) =>
        g.items.map((i) => i.to),
      ),
    ).not.toContain('/analytics/learning')
    expect(
      navigation(academy, [], academyPages, '/learning', false, ['lecturer']).flatMap((g) =>
        g.items.map((i) => i.to),
      ),
    ).toContain('/analytics/learning')
    expect(
      navigation(academy, [], academyPages, '/learning', true, ['participant']).flatMap((g) =>
        g.items.map((i) => i.to),
      ),
    ).toContain('/analytics/learning')
    const clientFinance = navigation(internalLms, [], fullPortal, '/client/finance/accounting', false, [
      'client',
    ]).flatMap((g) => g.items)
    expect(clientFinance.filter((item) => item.active).map((item) => [item.to, item.label])).toEqual([
      ['/client/finance', 'Unternehmensfinanzen'],
    ])
    expect(clientFinance.map((item) => item.to)).not.toContain('/finance')
    expect(clientFinance.map((item) => item.to)).not.toContain('/admin/finance')
    const adminFinance = navigation(
      internalLms,
      ['finance.manage'],
      fullPortal,
      '/admin/finance/exports',
      false,
      ['admin'],
    ).flatMap((g) => g.items)
    expect(adminFinance.filter((item) => item.active).map((item) => [item.to, item.label])).toEqual([
      ['/admin/finance', 'Finanzverwaltung'],
    ])
    expect(adminFinance.map((item) => item.to)).not.toContain('/finance')
    expect(adminFinance.map((item) => item.to)).not.toContain('/client/finance')
  })

  it('treats owner and admin roles as administrators even without explicit permission strings and routes finance.gross.read to incoming', () => {
    for (const role of ['owner', 'admin']) {
      const items = navigation(internalLms, ['finance.manage'], fullPortal, '/admin/finance', false, [
        role,
      ]).flatMap((g) => g.items)
      expect(items.filter((item) => item.active).map((item) => item.to)).toEqual(['/admin/finance'])

      const noPermItems = navigation(internalLms, [], fullPortal, '/admin', false, [role]).flatMap((g) =>
        g.items.map((i) => i.to),
      )
      expect(noPermItems).toContain('/admin')
      expect(noPermItems).toContain('/admin/platform')

      const hubs = hubRoutes(internalLms, [], fullPortal, false, [role]).map((h) => h.to)
      expect(hubs).toContain('/api')
      expect(hubs).toContain('/admin/mail')
      expect(hubs).toContain('/admin/audit')
    }
    const grossReader = navigation(
      internalLms,
      ['finance.gross.read'],
      fullPortal,
      '/admin/finance/incoming',
      false,
      [],
    ).flatMap((g) => g.items)
    expect(grossReader.filter((item) => item.active).map((item) => item.to)).toEqual([
      '/admin/finance/incoming',
    ])

    const lecturer = navigation(internalLms, [], fullPortal, '/finance', false, ['lecturer']).flatMap(
      (g) => g.items,
    )
    expect(lecturer.filter((item) => item.active).map((item) => [item.to, item.label])).toEqual([
      ['/finance', 'Meine Finanzen'],
    ])
  })

  it('keeps routes without their own entry highlighted under their hub', () => {
    const active = (path: string, roles: string[]) =>
      navigation(internalLms, [], fullPortal, path, false, roles)
        .flatMap((g) => g.items)
        .filter((item) => item.active)
        .map((item) => item.to)
    expect(active('/chat', ['lecturer'])).toEqual(['/communication'])
    expect(active('/chats/forum', ['lecturer'])).toEqual(['/communication'])
    expect(active('/announcements', ['lecturer'])).toEqual(['/communication'])
    expect(active('/changes', ['lecturer'])).toEqual(['/orders'])
    expect(active('/courses/exchange', ['client'])).toEqual(['/courses'])
    expect(routeTitle('/chats/forum')).toBe('Forum')
    expect(routeTitle('/profile')).toBe('Mein Profil')
    expect(routeTitle('/profile/contracts')).toBe('Meine Verträge')
    expect(routeTitle('/files')).toBe('Meine Dateien')
    expect(routeTitle('/settings')).toBe('Einstellungen')
    expect(routeTitle('/')).toBeUndefined()
  })

  it('exposes personal account routes in portal hubRoutes while respecting participant and guest boundaries', () => {
    const lecturerHubs = hubRoutes(internalLms, [], fullPortal, false, ['lecturer']).map((h) => h.to)
    for (const target of ['/profile', '/profile/contracts', '/files', '/settings', '/assistance']) {
      expect(lecturerHubs).toContain(target)
    }
    const participantHubs = hubRoutes(internalLms, [], fullPortal, false, ['participant']).map((h) => h.to)
    expect(participantHubs).toEqual(['/profile', '/settings'])

    const guestHubs = hubRoutes(internalLms, [], fullPortal, false, ['guest']).map((h) => h.to)
    expect(guestHubs).toEqual(['/profile', '/settings'])

    const guestNav = navigation(internalLms, [], fullPortal, '/', false, ['guest']).flatMap((g) =>
      g.items.map((i) => i.to),
    )
    expect(guestNav).toEqual(['/'])

    for (const allowed of ['/', '/profile', '/settings']) {
      expect(roleAllowsRoute(internalLms, [], ['guest'], true, allowed)).toBe(true)
    }
    for (const denied of [
      '/calendar',
      '/communication',
      '/chat',
      '/chats/forum',
      '/announcements',
      '/lms',
      '/files',
      '/profile/contracts',
      '/assistance',
      '/support',
      '/courses',
      '/admin',
    ]) {
      expect(roleAllowsRoute(internalLms, [], ['guest'], true, denied)).toBe(false)
    }

    for (const allowed of [
      '/',
      '/calendar',
      '/communication',
      '/chat',
      '/chat/room-1',
      '/notifications',
      '/lms',
      '/my-reviews',
      '/profile',
      '/settings',
      '/search',
    ]) {
      expect(roleAllowsRoute(internalLms, [], ['participant'], true, allowed)).toBe(true)
    }
    for (const denied of [
      '/files',
      '/profile/contracts',
      '/chats/forum',
      '/announcements',
      '/assistance',
      '/support',
      '/courses',
      '/jobs',
    ]) {
      expect(roleAllowsRoute(internalLms, [], ['participant'], true, denied)).toBe(false)
    }
    expect(roleAllowsRoute(internalLms, [], ['participant'], false, '/files')).toBe(true)
    expect(roleAllowsRoute(internalLms, ['users.manage'], ['guest'], true, '/admin')).toBe(true)
  })

  it('provides route titles for hub-only and finance routes', () => {
    const expected: readonly (readonly [string, string])[] = [
      ['/topics', 'Expertisen'],
      ['/people', 'Personen'],
      ['/people/123', 'Personen'],
      ['/enquiries', 'Kundenanfragen'],
      ['/enquiries/abc', 'Kundenanfragen'],
      ['/contracts', 'Verträge verwalten'],
      ['/admin/contracts', 'Verträge verwalten'],
      ['/courses/exchange', 'Kursimport und Export'],
      ['/admin/audit', 'Aktivitätsprotokoll'],
      ['/admin/mail', 'E-Mail & Zustellung'],
      ['/admin/platform', 'Plattform & E-Mail'],
      ['/admin/platform/lms', 'Lernplattform'],
      ['/admin/platform/branding', 'Erscheinungsbild'],
      ['/admin/platform/json', 'JSON-Import und Export'],
      ['/admin/white-label', 'White-Label-Einrichtung'],
      ['/admin/deletions', 'Löschvorgänge'],
      ['/admin/platform/support', 'Support-Posteingang'],
      ['/admin/platform/support/42', 'Support-Posteingang'],
      ['/finance', 'Meine Finanzen'],
      ['/client/finance', 'Unternehmensfinanzen'],
      ['/client/finance/accounting', 'Unternehmensfinanzen'],
      ['/admin/finance', 'Finanzverwaltung'],
    ]
    for (const [path, title] of expected) expect(routeTitle(path)).toBe(title)
  })

  it('shows only common routes while session roles are still loading for non-admin users', () => {
    const items = navigation(internalLms, [], fullPortal, '/', false, [], false).flatMap((g) => g.items)
    const paths = items.map((item) => item.to)
    expect(paths).toContain('/')
    expect(paths).toContain('/calendar')
    expect(paths).toContain('/communication')
    for (const restricted of [
      '/jobs',
      '/orders',
      '/courses',
      '/companies',
      '/people',
      '/finance',
      '/files',
      '/profile',
      '/settings',
    ]) {
      expect(paths).not.toContain(restricted)
    }
    const adminItems = navigation(internalLms, ['users.manage'], fullPortal, '/admin', false, [], false)
      .flatMap((g) => g.items)
      .map((i) => i.to)
    expect(adminItems).toContain('/admin')
    expect(adminItems).toContain('/admin/accounts')
    expect(adminItems).toContain('/admin/platform')
  })

  it('shows tailored Company navigation with dynamic labels and hides personal, footer, and lecturer-only routes', () => {
    const items = navigation(internalLms, [], fullPortal, '/companies', false, ['client']).flatMap(
      (g) => g.items,
    )
    const paths = items.map((item) => item.to)
    for (const expected of [
      '/',
      '/calendar',
      '/courses',
      '/templates',
      '/communication',
      '/readiness',
      '/my-reviews',
      '/companies',
      '/client/finance',
    ]) {
      expect(paths).toContain(expected)
    }
    for (const hidden of [
      '/jobs',
      '/orders',
      '/changes',
      '/delivery',
      '/lms',
      '/admin',
      '/finance',
      '/admin/finance',
      '/search',
      '/notifications',
      '/announcements',
      '/files',
      '/profile',
      '/settings',
      '/assistance',
      '/help',
      '/support',
      '/profile/contracts',
      '/courses/exchange',
      '/people',
    ]) {
      expect(paths).not.toContain(hidden)
    }
    expect(items.find((i) => i.to === '/companies')?.label).toBe('Mein Unternehmen')

    const noLmsItems = navigation(internal, [], fullPortal, '/delivery', false, ['client']).flatMap(
      (g) => g.items,
    )
    expect(noLmsItems.map((i) => i.to)).not.toContain('/delivery')
    expect(noLmsItems.map((i) => i.to)).toContain('/my-reviews')
  })

  it('shows tailored Lecturer navigation and hides /people, /companies, and moved personal routes', () => {
    for (const role of ['lecturer', 'senior_lecturer']) {
      const items = navigation(internalLms, [], fullPortal, '/jobs', false, [role]).flatMap((g) => g.items)
      const paths = items.map((i) => i.to)
      for (const expected of [
        '/',
        '/calendar',
        '/jobs',
        '/orders',
        '/courses',
        '/templates',
        '/readiness',
        '/lms',
        '/delivery',
        '/my-reviews',
        '/communication',
        '/finance',
      ]) {
        expect(paths).toContain(expected)
      }
      expect(items.find((i) => i.to === '/delivery')?.label).toBe('Klassenbuch')
      for (const hidden of [
        '/people',
        '/companies',
        '/courses/exchange',
        '/admin',
        '/client/finance',
        '/admin/finance',
        '/changes',
        '/files',
        '/profile',
        '/settings',
        '/assistance',
        '/profile/contracts',
      ]) {
        expect(paths).not.toContain(hidden)
      }
    }
    const noLmsLecturer = navigation(internal, [], fullPortal, '/delivery', false, ['lecturer']).flatMap(
      (g) => g.items,
    )
    expect(noLmsLecturer.map((i) => i.to)).not.toContain('/delivery')
    expect(noLmsLecturer.map((i) => i.to)).not.toContain('/lms')
  })

  it('shows clean Participant-only LMS navigation', () => {
    const paths = navigation(internalLms, [], fullPortal, '/lms', false, ['participant']).flatMap((g) =>
      g.items.map((i) => i.to),
    )
    expect(paths).toEqual(['/', '/calendar', '/communication', '/lms', '/my-reviews'])
    for (const hidden of [
      '/templates',
      '/jobs',
      '/orders',
      '/changes',
      '/finance',
      '/files',
      '/profile',
      '/settings',
      '/assistance',
      '/profile/contracts',
      '/readiness',
      '/delivery',
      '/people',
      '/companies',
      '/courses/exchange',
    ]) {
      expect(paths).not.toContain(hidden)
    }
  })

  it('unions routes for multi-role users without admin permissions', () => {
    const items = navigation(internalLms, [], fullPortal, '/', false, ['client', 'lecturer']).flatMap(
      (g) => g.items,
    )
    const paths = items.map((item) => item.to)
    for (const expected of ['/companies', '/jobs', '/orders', '/delivery', '/my-reviews', '/lms']) {
      expect(paths).toContain(expected)
    }
    for (const hidden of ['/people', '/courses/exchange']) {
      expect(paths).not.toContain(hidden)
    }
    expect(items.find((i) => i.to === '/companies')?.label).toBe('Unternehmen')
  })

  it('exposes only the slimmed Verwaltung entries, assigns semantic tones, and routes nested hub links to their parent', () => {
    const grants = [
      'users.manage',
      'courses.manage',
      'jobs.manage',
      'organisations.manage',
      'taxonomy.manage',
      'contracts.manage',
      'mail.settings.manage',
      'support.manage',
      'audit.read',
    ]
    const activeFor = (path: string) =>
      navigation(internalLms, grants, fullPortal, path, false, ['admin'])
        .flatMap((g) => g.items)
        .filter((i) => i.active)
        .map((i) => i.to)
    const paths = navigation(internalLms, grants, fullPortal, '/admin', false, ['client']).flatMap((g) =>
      g.items.map((i) => i.to),
    )
    for (const expected of [
      '/admin',
      '/control-center',
      '/admin/accounts',
      '/companies',
      '/job-board',
      '/admin/platform/support',
      '/admin/platform',
    ]) {
      expect(paths).toContain(expected)
    }
    for (const removed of [
      '/courses/exchange',
      '/topics',
      '/people',
      '/enquiries',
      '/admin/contracts',
      '/contracts',
      '/admin/audit',
      '/api',
    ]) {
      expect(paths).not.toContain(removed)
    }
    expect(activeFor('/admin/accounts')).toEqual(['/admin/accounts'])
    expect(activeFor('/admin/platform')).toEqual(['/admin/platform'])
    expect(activeFor('/admin/mail')).toEqual(['/admin/platform'])
    expect(activeFor('/admin/white-label')).toEqual(['/admin/platform'])
    expect(activeFor('/admin/deletions')).toEqual(['/admin/platform'])
    expect(activeFor('/admin/platform/support')).toEqual(['/admin/platform/support'])
    expect(activeFor('/admin/platform/support/42')).toEqual(['/admin/platform/support'])
    expect(activeFor('/topics')).toEqual(['/admin'])
    expect(activeFor('/enquiries')).toEqual(['/admin'])
    expect(activeFor('/people')).toEqual(['/admin'])
    expect(activeFor('/admin/contracts')).toEqual(['/admin'])
    expect(activeFor('/admin/audit')).toEqual(['/admin/platform'])
    expect(activeFor('/api')).toEqual(['/admin/platform'])
    expect(activeFor('/api/docs')).toEqual(['/admin/platform'])

    const adminGroups = navigation(
      internalLms,
      [...grants, 'finance.manage'],
      new Set([...fullPortal, '/admin/finance', '/client/finance']),
      '/admin/finance',
      false,
      ['admin'],
    )
    expect(adminGroups.map((g) => [g.id, g.tone])).toEqual([
      ['workspace', 'blue'],
      ['teaching', 'mint'],
      ['orders-finance', 'yellow'],
      ['admin', 'lilac'],
    ])
    expect(adminGroups.find((g) => g.label === 'Verwaltung')?.items.map((i) => i.to)).toContain(
      '/admin/finance',
    )
    expect(adminGroups.find((g) => g.label === 'Aufträge & Finanzen')?.items.map((i) => i.to)).not.toContain(
      '/admin/finance',
    )
    const lecturerGroups = navigation(internalLms, [], fullPortal, '/finance', false, ['lecturer'])
    expect(lecturerGroups.find((g) => g.label === 'Aufträge & Finanzen')?.items.map((i) => i.to)).toContain(
      '/finance',
    )
    const clientGroups = navigation(internalLms, [], fullPortal, '/client/finance', false, ['client'])
    expect(clientGroups.find((g) => g.label === 'Aufträge & Finanzen')?.items.map((i) => i.to)).toContain(
      '/client/finance',
    )
  })

  it('keeps /my-reviews visible without LMS while keeping /lms and /delivery gated', () => {
    for (const role of ['client', 'lecturer', 'participant']) {
      const paths = navigation(internal, [], fullPortal, '/my-reviews', false, [role]).flatMap((g) =>
        g.items.map((i) => i.to),
      )
      expect(paths).toContain('/my-reviews')
      expect(paths).not.toContain('/lms')
      expect(paths).not.toContain('/delivery')
    }
  })

  it('gates /wiki navigation strictly on wiki.manage permission', () => {
    const withWiki = new Set([...fullPortal, '/wiki'])
    for (const role of ['client', 'lecturer', 'participant', 'admin', 'management']) {
      const withoutPerm = navigation(internalLms, [], withWiki, '/wiki', false, [role]).flatMap((g) =>
        g.items.map((i) => i.to),
      )
      expect(withoutPerm).not.toContain('/wiki')
    }
    const grantedAdmin = navigation(internalLms, ['wiki.manage'], withWiki, '/wiki', false, [
      'admin',
    ]).flatMap((g) => g.items)
    expect(grantedAdmin.find((i) => i.to === '/wiki')?.active).toBe(true)

    const grantedLecturer = navigation(internalLms, ['wiki.manage'], withWiki, '/wiki', false, [
      'lecturer',
    ]).flatMap((g) => g.items.map((i) => i.to))
    expect(grantedLecturer).toContain('/wiki')
    expect(grantedLecturer).not.toContain('/admin')
    expect(routeTitle('/wiki')).toBe('Wiki')
    const hubsWithoutWiki = hubRoutes(internalLms, [], withWiki, false, ['lecturer']).map((h) => h.to)
    expect(hubsWithoutWiki).not.toContain('/wiki')
    const hubsWithWiki = hubRoutes(internalLms, ['wiki.manage'], withWiki, false, ['lecturer']).map(
      (h) => h.to,
    )
    expect(hubsWithWiki).toContain('/wiki')
    const guestWithWiki = navigation(internalLms, ['wiki.manage'], withWiki, '/wiki', false, [
      'guest',
    ]).flatMap((g) => g.items.map((i) => i.to))
    expect(guestWithWiki).toEqual(['/'])
  })

  it('highlights Academy learning analytics across redirected variants and hides non-settled hub entries', () => {
    const academyPages = new Set([
      '/learning',
      '/timetable',
      '/analytics/learning',
      '/settings',
      '/assistance',
    ])
    for (const variant of [
      '/analytics/learning',
      '/finance/analytics/learning',
      '/admin/finance/analytics/learning',
      '/client/finance/analytics/learning',
    ]) {
      const items = navigation(academy, ['courses.manage'], academyPages, variant, true, ['admin']).flatMap(
        (g) => g.items,
      )
      expect(items.filter((i) => i.active).map((i) => i.to)).toEqual(['/analytics/learning'])
      expect(routeTitle(variant)).toBe('Lernfortschritt')
    }
    const loadingHubs = hubRoutes(internalLms, [], fullPortal, false, [], false).map((h) => h.to)
    expect(loadingHubs).toEqual(['/profile', '/settings'])
  })
})
