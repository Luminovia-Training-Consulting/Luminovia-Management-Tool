import { describe, expect, it } from 'vitest'
import { navigation, editionAllows } from '../app/lib/navigation'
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
  '/admin/audit',
  '/profile',
  '/profile/contracts',
])
const links = (flags: Installation, path: string, grants: string[] = []) =>
  navigation(flags, grants, pages, path).flatMap((g) => g.items)

describe('Navigation and cross-edition isolation', () => {
  it('excludes missing screens and paused learning features, retaining core courses', () => {
    const list = links(internal, '/courses').map((link) => link.to)
    expect(list).toContain('/courses')
    for (const path of ['/admin', '/lms', '/delivery', '/learning', '/timetable', '/courses/exchange'])
      expect(list).not.toContain(path)
  })
  it('picks the nearest parent without two active destinations', () => {
    const list = links(internal, '/courses/exchange', ['courses.manage'])
    expect(list.filter((link) => link.active).map((x) => x.to)).toEqual(['/courses/exchange'])
    expect(
      links(internal, '/admin/audit', ['audit.activity.read'])
        .filter((link) => link.active)
        .map((x) => x.to),
    ).toEqual(['/admin/audit'])
    expect(
      links(internal, '/profile/contracts')
        .filter((link) => link.active)
        .map((x) => x.to),
    ).toEqual(['/profile/contracts'])
  })
  it('limits academy and internal routes independently of menu visibility', () => {
    expect(links(academy, '/learning', ['courses.manage', 'jobs.manage']).map((x) => x.to)).toEqual([
      '/learning',
      '/timetable',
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
  const links = (access: boolean) =>
    navigation(academy, ['users.manage'], available, '/administration', access).flatMap((g) =>
      g.items.map((i) => i.to),
    )
  expect(links(false)).toEqual(['/support/access'])
  expect(links(true)).toEqual(['/support/access', '/administration'])
})

it('wires /assistance and /help in both internal and Academy navigation', () => {
  const available = new Set(['/assistance', '/help', '/support', '/support/access'])
  expect(editionAllows(internal, '/assistance')).toBe(true)
  expect(editionAllows(internal, '/help')).toBe(true)
  expect(editionAllows(academy, '/assistance')).toBe(true)
  expect(editionAllows(academy, '/help')).toBe(true)
  expect(navigation(internal, [], available, '/assistance').flatMap((g) => g.items.map((i) => i.to))).toEqual(
    ['/assistance', '/help', '/support'],
  )
  expect(navigation(academy, [], available, '/assistance').flatMap((g) => g.items.map((i) => i.to))).toEqual([
    '/assistance',
    '/help',
    '/support/access',
  ])
  expect(
    navigation(internal, [], available, '/help')
      .flatMap((g) => g.items)
      .filter((i) => i.active)
      .map((i) => i.to),
  ).toEqual(['/help'])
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
    '/readiness',
    '/lms',
    '/delivery',
    '/my-reviews',
    '/companies',
    '/people',
    '/finance',
    '/profile/contracts',
    '/profile',
    '/settings',
    '/assistance',
    '/help',
    '/support',
    '/admin',
    '/admin/accounts',
    '/admin/contracts',
    '/admin/audit',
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
      ['/finance', 'Finanzen'],
    ])
    const adminFinance = navigation(
      internalLms,
      ['finance.manage'],
      fullPortal,
      '/admin/finance/exports',
      false,
      ['admin'],
    ).flatMap((g) => g.items)
    expect(adminFinance.filter((item) => item.active).map((item) => [item.to, item.label])).toEqual([
      ['/finance', 'Finanzen'],
    ])
  })

  it('shows only common routes while session roles are still loading for non-admin users', () => {
    const items = navigation(internalLms, [], fullPortal, '/', false, [], false).flatMap((g) => g.items)
    const paths = items.map((item) => item.to)
    expect(paths).toContain('/')
    expect(paths).toContain('/calendar')
    for (const restricted of ['/jobs', '/orders', '/courses', '/companies', '/people', '/finance']) {
      expect(paths).not.toContain(restricted)
    }
    const adminItems = navigation(internalLms, ['users.manage'], fullPortal, '/admin', false, [], false)
      .flatMap((g) => g.items)
      .map((i) => i.to)
    expect(adminItems).toContain('/admin')
    expect(adminItems).toContain('/admin/accounts')
  })

  it('shows tailored Company navigation with dynamic labels and hides lecturer-only routes', () => {
    const items = navigation(internalLms, [], fullPortal, '/companies', false, ['client']).flatMap(
      (g) => g.items,
    )
    const paths = items.map((item) => item.to)
    for (const expected of [
      '/',
      '/search',
      '/calendar',
      '/courses',
      '/templates',
      '/courses/exchange',
      '/files',
      '/chat',
      '/chats/forum',
      '/notifications',
      '/announcements',
      '/readiness',
      '/delivery',
      '/my-reviews',
      '/companies',
      '/people',
      '/finance',
      '/profile/contracts',
      '/profile',
      '/settings',
      '/assistance',
      '/help',
      '/support',
    ]) {
      expect(paths).toContain(expected)
    }
    for (const hidden of ['/jobs', '/orders', '/changes', '/lms', '/admin']) {
      expect(paths).not.toContain(hidden)
    }
    expect(items.find((i) => i.to === '/companies')?.label).toBe('Mein Unternehmen')
    expect(items.find((i) => i.to === '/people')?.label).toBe('Dozenten & Bewertungen')
    expect(items.find((i) => i.to === '/delivery')?.label).toBe('Leistungsnachweise')
    expect(items.find((i) => i.to === '/profile/contracts')?.label).toBe('Verträge')

    const noLmsItems = navigation(internal, [], fullPortal, '/delivery', false, ['client']).flatMap(
      (g) => g.items,
    )
    expect(noLmsItems.find((i) => i.to === '/delivery')?.label).toBe('Leistungsnachweise')
    expect(noLmsItems.map((i) => i.to)).not.toContain('/my-reviews')
  })

  it('shows tailored Lecturer navigation and hides /people and /companies', () => {
    for (const role of ['lecturer', 'senior_lecturer']) {
      const paths = navigation(internalLms, [], fullPortal, '/jobs', false, [role]).flatMap((g) =>
        g.items.map((i) => i.to),
      )
      for (const expected of [
        '/',
        '/search',
        '/calendar',
        '/jobs',
        '/orders',
        '/courses',
        '/templates',
        '/readiness',
        '/lms',
        '/delivery',
        '/my-reviews',
        '/files',
        '/chat',
        '/chats/forum',
        '/notifications',
        '/announcements',
        '/changes',
        '/finance',
        '/profile/contracts',
        '/profile',
        '/settings',
        '/assistance',
        '/help',
        '/support',
      ]) {
        expect(paths).toContain(expected)
      }
      for (const hidden of ['/people', '/companies', '/courses/exchange', '/admin']) {
        expect(paths).not.toContain(hidden)
      }
    }
    const noLmsLecturer = navigation(internal, [], fullPortal, '/delivery', false, ['lecturer']).flatMap(
      (g) => g.items,
    )
    expect(noLmsLecturer.find((i) => i.to === '/delivery')?.label).toBe('Leistungsnachweise')
    expect(noLmsLecturer.map((i) => i.to)).not.toContain('/lms')
  })

  it('shows clean Participant-only LMS navigation', () => {
    const paths = navigation(internalLms, [], fullPortal, '/lms', false, ['participant']).flatMap((g) =>
      g.items.map((i) => i.to),
    )
    expect(paths).toEqual([
      '/',
      '/calendar',
      '/files',
      '/chat',
      '/chats/forum',
      '/notifications',
      '/announcements',
      '/lms',
      '/my-reviews',
      '/profile',
      '/settings',
      '/assistance',
      '/help',
      '/support',
    ])
    for (const hidden of [
      '/templates',
      '/jobs',
      '/orders',
      '/changes',
      '/finance',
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
    for (const expected of [
      '/companies',
      '/people',
      '/courses/exchange',
      '/jobs',
      '/orders',
      '/delivery',
      '/changes',
      '/my-reviews',
      '/lms',
    ]) {
      expect(paths).toContain(expected)
    }
    expect(items.find((i) => i.to === '/companies')?.label).toBe('Unternehmen')
    expect(items.find((i) => i.to === '/people')?.label).toBe('Personen')
    expect(items.find((i) => i.to === '/profile/contracts')?.label).toBe('Meine Verträge')
  })

  it('keeps full permission-based admin navigation when admin/management role or adminAccess permission is present', () => {
    const paths = navigation(
      internalLms,
      ['organisations.manage', 'users.manage'],
      fullPortal,
      '/admin',
      false,
      ['client'],
    ).flatMap((g) => g.items.map((i) => i.to))
    expect(paths).toContain('/admin')
    expect(paths).toContain('/admin/accounts')
    expect(paths).toContain('/companies')
  })
})
