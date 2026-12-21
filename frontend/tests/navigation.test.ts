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
