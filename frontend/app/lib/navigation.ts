import type { Component } from 'vue'
import {
  Inbox,
  BookOpen,
  CalendarDays,
  LayoutDashboard,
  MessagesSquare,
  BriefcaseBusiness,
  UserRound,
  Wallet,
  Files,
  ClipboardCheck,
  Building2,
  FolderOpen,
  UserCog,
  Columns3,
  SlidersHorizontal,
  GraduationCap,
  ListChecks,
  BookMarked,
  LifeBuoy,
  ServerCog,
  Settings2,
  Star,
  Library,
  ScrollText,
  ListTodo,
  Gauge,
  BookOpenCheck,
  ChartColumn,
} from 'lucide-vue-next'
import type { Installation } from './installation'
import { financeWorkspaceAccess } from './finance-routes'

type Page = {
  to: string
  label: string
  icon: Component
  any?: readonly string[]
  learning?: boolean
  academyAdmin?: boolean
  /** Further route prefixes that keep this entry highlighted. */
  also?: readonly string[]
  finance?: 'personal' | 'company' | 'staff'
}
type Group = { label: string; items: Page[] }
const adminAccess = [
  'users.manage',
  'courses.manage',
  'jobs.manage',
  'organisations.manage',
  'taxonomy.manage',
  'contracts.manage',
  'mail.settings.manage',
  'announcements.manage',
  'support.manage',
  'audit.read',
  'audit.activity.read',
  'finance.gross.read',
  'finance.manage',
]
const platformAccess = [
  'mail.settings.manage',
  'announcements.manage',
  'support.manage',
  'audit.read',
  'audit.activity.read',
  'users.manage',
]
const portal: Group[] = [
  {
    label: 'Arbeitsbereich',
    items: [
      { to: '/', label: 'Übersicht', icon: LayoutDashboard },
      { to: '/calendar', label: 'Kalender', icon: CalendarDays },
      { to: '/courses', label: 'Kurse', icon: BookOpen, also: ['/courses/exchange'] },
      { to: '/templates', label: 'Vorlagen', icon: Files },
      { to: '/jobs', label: 'Stellenbörse', icon: BriefcaseBusiness },
      { to: '/files', label: 'Dateien', icon: FolderOpen },
      {
        to: '/communication',
        label: 'Kommunikation',
        icon: MessagesSquare,
        also: ['/chat', '/chats', '/announcements'],
      },
    ],
  },
  {
    label: 'Unterricht',
    items: [
      { to: '/readiness', label: 'Kursvorbereitung', icon: ListChecks },
      { to: '/lms', label: 'Lernplattform', icon: GraduationCap, learning: true },
      { to: '/delivery', label: 'Klassenbuch', icon: BookMarked, learning: true },
      { to: '/my-reviews', label: 'Meine Bewertungen', icon: Star, learning: true },
    ],
  },
  {
    label: 'Aufträge und Konto',
    items: [
      { to: '/orders', label: 'Bestätigte Aufträge', icon: ClipboardCheck, also: ['/changes'] },
      { to: '/finance', label: 'Meine Finanzen', icon: Wallet, finance: 'personal' },
      { to: '/client/finance', label: 'Unternehmensfinanzen', icon: Building2, finance: 'company' },
      { to: '/admin/finance', label: 'Finanzverwaltung', icon: ChartColumn, finance: 'staff' },
      { to: '/profile', label: 'Mein Profil', icon: UserRound, also: ['/profile/contracts'] },
      { to: '/settings', label: 'Einstellungen', icon: Settings2 },
      { to: '/assistance', label: 'Hilfe und Support', icon: LifeBuoy, also: ['/help', '/support'] },
    ],
  },
  {
    label: 'Verwaltung',
    items: [
      {
        to: '/admin',
        label: 'Verwaltungsübersicht',
        icon: SlidersHorizontal,
        any: adminAccess,
        also: [
          '/topics',
          '/people',
          '/enquiries',
          '/admin/contracts',
          '/contracts',
          '/admin/audit',
          '/admin/lecturer-blocks',
          '/admin/assignment-customer',
          '/admin/files',
          '/admin/announcements',
          '/admin/clients',
          '/admin/operations',
          '/admin/directory',
        ],
      },
      { to: '/workbench', label: 'Aufgaben', icon: ListTodo, any: ['courses.manage'], learning: true },
      { to: '/control-center', label: 'Leitstand', icon: Gauge, any: ['jobs.manage'] },
      { to: '/admin/accounts', label: 'Benutzerkonten', icon: UserCog, any: ['users.manage'] },
      { to: '/companies', label: 'Unternehmen', icon: Building2, any: ['organisations.manage'] },
      { to: '/job-board', label: 'Auftragsverwaltung', icon: Columns3, any: ['jobs.manage'] },
      {
        to: '/admin/platform/support',
        label: 'Support-Posteingang',
        icon: Inbox,
        any: ['support.manage'],
      },
      {
        to: '/admin/platform',
        label: 'Plattform & E-Mail',
        icon: ServerCog,
        any: platformAccess,
        also: ['/admin/mail', '/admin/white-label', '/admin/deletions', '/admin/platform/system'],
      },
    ],
  },
]
const academy: Group[] = [
  {
    label: 'Lernen',
    items: [
      { to: '/learning', label: 'Meine Kurse', icon: Library },
      { to: '/timetable', label: 'Stundenplan', icon: CalendarDays },
      { to: '/analytics/learning', label: 'Lernfortschritt', icon: BookOpenCheck },
      { to: '/settings', label: 'Einstellungen', icon: Settings2 },
      { to: '/assistance', label: 'Hilfe', icon: LifeBuoy, also: ['/help'] },
      { to: '/support/access', label: 'Supportzugriff', icon: LifeBuoy },
      { to: '/administration', label: 'Verwaltung', icon: ScrollText, academyAdmin: true },
    ],
  },
]
const academyRoutes = new Set([
  '/',
  '/learning',
  '/lms',
  '/courses',
  '/timetable',
  '/settings',
  '/security',
  '/notifications',
  '/analytics/learning',
  '/finance/analytics/learning',
  '/admin/finance/analytics/learning',
  '/client/finance/analytics/learning',
  '/administration',
  '/administration/audit',
  '/administration/mail',
  '/assistance',
  '/help',
  '/support/access',
  '/auth/password',
  '/api',
  '/api/docs',
  '/api/swagger',
  '/lti/authorize',
  '/lti/selection',
])
const commonRoleRoutes = new Set([
  '/',
  '/calendar',
  '/files',
  '/communication',
  '/profile',
  '/settings',
  '/assistance',
])
const clientRoutes = new Set([
  '/courses',
  '/templates',
  '/readiness',
  '/delivery',
  '/my-reviews',
  '/companies',
])
const lecturerRoutes = new Set([
  '/jobs',
  '/orders',
  '/courses',
  '/templates',
  '/readiness',
  '/lms',
  '/delivery',
  '/my-reviews',
])
const participantRoutes = new Set(['/lms', '/my-reviews'])
export function editionAllows(flags: Installation, path: string) {
  if (flags.academy) return academyRoutes.has(path)
  return ![
    '/administration',
    '/administration/audit',
    '/administration/mail',
    '/support/access',
    '/timetable',
  ].includes(path)
}
export function hasAdminAccess(permissions: readonly string[]) {
  return adminAccess.some((p) => permissions.includes(p))
}
export function navigation(
  flags: Installation,
  permissions: readonly string[],
  paths: ReadonlySet<string>,
  path: string,
  academyAdmin = false,
  roles?: readonly string[],
  rolesLoaded = true,
) {
  const hasStaffOrAdmin =
    Boolean(roles?.some((r) => r === 'admin' || r === 'owner' || r === 'management')) ||
    hasAdminAccess(permissions)
  const isClient = Boolean(roles?.includes('client'))
  const isLecturer = Boolean(roles?.some((r) => r === 'lecturer' || r === 'senior_lecturer'))
  const isParticipant = Boolean(roles?.includes('participant'))
  const isParticipantOnly = isParticipant && !isClient && !isLecturer && !hasStaffOrAdmin && !academyAdmin
  const waitingForRoles = !flags.academy && !hasStaffOrAdmin && !rolesLoaded
  const roleFiltered =
    waitingForRoles ||
    (!flags.academy &&
      Boolean(roles?.length) &&
      !hasStaffOrAdmin &&
      (isClient || isLecturer || isParticipant))
  const allowedByRole = new Set(commonRoleRoutes)
  if (!waitingForRoles && roleFiltered) {
    if (isClient) for (const route of clientRoutes) allowedByRole.add(route)
    if (isLecturer) for (const route of lecturerRoutes) allowedByRole.add(route)
    if (isParticipant) for (const route of participantRoutes) allowedByRole.add(route)
  }
  const clientOnly = !waitingForRoles && roleFiltered && isClient && !isLecturer
  const lecturerOnly = !waitingForRoles && roleFiltered && isLecturer && !isClient
  const labelFor = (link: Page) => {
    if (lecturerOnly && link.to === '/courses') return 'Meine Kurse'
    if (!clientOnly) return link.label
    if (link.to === '/companies') return 'Mein Unternehmen'
    return link.label
  }
  const finance = financeWorkspaceAccess(roles, permissions)
  const financeOpen = (scope: NonNullable<Page['finance']>) =>
    scope === 'personal'
      ? finance.personal.overview
      : scope === 'company'
        ? finance.company.accounting
        : finance.staff.overview || finance.staff.analytics
  const groups = (flags.academy ? academy : portal)
    .map((group) => ({
      ...group,
      items: group.items.filter((link) => {
        if (link.finance) return paths.has('/finance') && financeOpen(link.finance)
        if (!paths.has(link.to)) return false
        if (link.learning && !flags.lms) return false
        if (link.to === '/delivery' && clientOnly) return false
        if (link.academyAdmin && !academyAdmin) return false
        if (flags.academy && link.to === '/analytics/learning' && isParticipantOnly) return false
        if (roleFiltered) return allowedByRole.has(link.to)
        return !link.any || link.any.some((p) => permissions.includes(p))
      }),
    }))
    .filter((group) => group.items.length > 0)
  const matches = (prefix: string) => path === prefix || path.startsWith(prefix + '/')
  const current = groups
    .flatMap((g) => g.items)
    .flatMap((link) =>
      [link.to, ...(link.also ?? [])].filter(matches).map((prefix) => ({ link, length: prefix.length })),
    )
    .sort((a, b) => b.length - a.length)[0]?.link
  return groups.map((group) => ({
    ...group,
    items: group.items.map((link) => ({
      to:
        link.finance === 'staff' && !finance.staff.overview && finance.staff.analytics
          ? '/admin/finance/analytics'
          : link.to,
      label: labelFor(link),
      icon: link.icon,
      active: link.to === current?.to,
    })),
  }))
}

/** Headings for routes that are reachable from hubs or the header but have no sidebar entry of their own. */
const routeTitles: readonly (readonly [string, string])[] = [
  ['/search', 'Suche'],
  ['/notifications', 'Benachrichtigungen'],
  ['/announcements', 'Ankündigungen'],
  ['/chat', 'Chats'],
  ['/chats/forum', 'Forum'],
  ['/help', 'Hilfekatalog'],
  ['/support', 'Meine Tickets'],
  ['/support/access', 'Supportzugriff'],
  ['/changes', 'Auftragsänderungen'],
  ['/profile/contracts', 'Meine Verträge'],
  ['/topics', 'Expertisen'],
  ['/people', 'Personen'],
  ['/enquiries', 'Kundenanfragen'],
  ['/contracts', 'Verträge verwalten'],
  ['/admin/contracts', 'Verträge verwalten'],
  ['/courses/exchange', 'Kursimport und Export'],
  ['/admin/audit', 'Aktivitätsprotokoll'],
  ['/admin/mail', 'E-Mail & Zustellung'],
  ['/admin/platform', 'Plattform & E-Mail'],
  ['/admin/platform/lms', 'Lernplattform'],
  ['/admin/platform/system', 'System, Speicher & Releases'],
  ['/admin/platform/branding', 'Erscheinungsbild'],
  ['/admin/platform/json', 'JSON-Import und Export'],
  ['/admin/platform/support', 'Support-Posteingang'],
  ['/admin/white-label', 'White-Label-Einrichtung'],
  ['/admin/deletions', 'Löschvorgänge'],
  ['/admin/announcements', 'Ankündigungen verwalten'],
  ['/admin/lecturer-blocks', 'Dozentensperren'],
  ['/admin/assignment-customer', 'Kundendaten bei Aufträgen'],
  ['/admin/files', 'Dateibibliothek'],
  ['/admin/clients', 'Unternehmen'],
  ['/admin/operations', 'Betrieb'],
  ['/admin/directory', 'Verzeichnis'],
  ['/finance', 'Meine Finanzen'],
  ['/client/finance', 'Unternehmensfinanzen'],
  ['/admin/finance', 'Finanzverwaltung'],
]

/** Title of a route that is not (or only indirectly) part of the navigation. Longest prefix wins. */
export function routeTitle(path: string) {
  return routeTitles
    .filter(([prefix]) => path === prefix || path.startsWith(prefix + '/'))
    .sort((a, b) => b[0].length - a[0].length)[0]?.[1]
}
