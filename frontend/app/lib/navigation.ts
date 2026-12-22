import type { Component } from 'vue'
import {
  Bell,
  Search,
  Inbox,
  BookOpen,
  CalendarDays,
  LayoutDashboard,
  Users,
  MessagesSquare,
  BriefcaseBusiness,
  UserRound,
  Wallet,
  Files,
  ClipboardCheck,
  FilePenLine,
  Building2,
  FolderOpen,
  FileSignature,
  UserCog,
  Columns3,
  FileJson,
  SlidersHorizontal,
  GraduationCap,
  ListChecks,
  BookMarked,
  LifeBuoy,
  History,
  MessageSquareText,
  Settings2,
  Star,
  Megaphone,
  Library,
  ScrollText,
  Tags,
  ListTodo,
  Gauge,
  BookOpenCheck,
} from 'lucide-vue-next'
import type { Installation } from './installation'

type Page = {
  to: string
  label: string
  icon: Component
  any?: readonly string[]
  learning?: boolean
  academyAdmin?: boolean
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
const portal: Group[] = [
  {
    label: 'Arbeitsbereich',
    items: [
      { to: '/', label: 'Übersicht', icon: LayoutDashboard },
      { to: '/search', label: 'Suche', icon: Search },
      { to: '/calendar', label: 'Kalender', icon: CalendarDays },
      { to: '/courses', label: 'Kurse', icon: BookOpen },
      { to: '/templates', label: 'Vorlagen', icon: Files },
      { to: '/jobs', label: 'Stellenbörse', icon: BriefcaseBusiness },
      { to: '/files', label: 'Dateien', icon: FolderOpen },
      { to: '/chat', label: 'Chats', icon: MessagesSquare },
      { to: '/chats/forum', label: 'Forum', icon: MessageSquareText },
      { to: '/notifications', label: 'Benachrichtigungen', icon: Bell },
      { to: '/announcements', label: 'Ankündigungen', icon: Megaphone },
    ],
  },
  {
    label: 'Unterricht',
    items: [
      { to: '/readiness', label: 'Kursvorbereitung', icon: ListChecks },
      { to: '/lms', label: 'Lernplattform', icon: GraduationCap, learning: true },
      { to: '/delivery', label: 'Klassenbuch', icon: BookMarked },
      { to: '/my-reviews', label: 'Meine Bewertungen', icon: Star, learning: true },
    ],
  },
  {
    label: 'Aufträge und Konto',
    items: [
      { to: '/orders', label: 'Bestätigte Aufträge', icon: ClipboardCheck },
      { to: '/changes', label: 'Auftragsänderungen', icon: FilePenLine },
      { to: '/finance', label: 'Finanzen', icon: Wallet },
      { to: '/profile/contracts', label: 'Meine Verträge', icon: FileSignature },
      { to: '/profile', label: 'Mein Profil', icon: UserRound },
      { to: '/settings', label: 'Einstellungen', icon: Settings2 },
      { to: '/assistance', label: 'Hilfe und Support', icon: LifeBuoy },
      { to: '/help', label: 'Hilfekatalog', icon: BookOpen },
      { to: '/support', label: 'Meine Tickets', icon: MessageSquareText },
    ],
  },
  {
    label: 'Verwaltung',
    items: [
      { to: '/admin', label: 'Verwaltungsübersicht', icon: SlidersHorizontal, any: adminAccess },
      { to: '/workbench', label: 'Aufgaben', icon: ListTodo, any: ['courses.manage'], learning: true },
      { to: '/control-center', label: 'Leitstand', icon: Gauge, any: ['jobs.manage'] },
      { to: '/topics', label: 'Expertisen', icon: Tags, any: ['taxonomy.manage'] },
      { to: '/people', label: 'Personen', icon: Users },
      { to: '/admin/accounts', label: 'Benutzerkonten', icon: UserCog, any: ['users.manage'] },
      { to: '/enquiries', label: 'Kundenanfragen', icon: Inbox, any: ['organisations.manage'] },
      { to: '/companies', label: 'Unternehmen', icon: Building2, any: ['organisations.manage'] },
      { to: '/job-board', label: 'Auftragsverwaltung', icon: Columns3, any: ['jobs.manage'] },
      { to: '/admin/contracts', label: 'Verträge verwalten', icon: FileSignature, any: ['contracts.manage'] },
      { to: '/courses/exchange', label: 'Kursimport und Export', icon: FileJson, any: ['courses.manage'] },
      {
        to: '/admin/audit',
        label: 'Aktivitätsprotokoll',
        icon: History,
        any: ['audit.read', 'audit.activity.read'],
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
      { to: '/notifications', label: 'Benachrichtigungen', icon: Bell },
      { to: '/analytics/learning', label: 'Lernfortschritt', icon: BookOpenCheck },
      { to: '/settings', label: 'Einstellungen', icon: Settings2 },
      { to: '/assistance', label: 'Hilfe', icon: LifeBuoy },
      { to: '/help', label: 'Hilfekatalog', icon: BookOpen },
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
  '/chat',
  '/chats/forum',
  '/notifications',
  '/announcements',
  '/profile',
  '/settings',
  '/assistance',
  '/help',
  '/support',
])
const clientRoutes = new Set([
  '/search',
  '/courses',
  '/templates',
  '/courses/exchange',
  '/readiness',
  '/delivery',
  '/my-reviews',
  '/companies',
  '/people',
  '/finance',
  '/profile/contracts',
])
const lecturerRoutes = new Set([
  '/search',
  '/jobs',
  '/orders',
  '/courses',
  '/templates',
  '/readiness',
  '/lms',
  '/delivery',
  '/my-reviews',
  '/changes',
  '/finance',
  '/profile/contracts',
])
const participantRoutes = new Set(['/lms', '/my-reviews'])
function normalizeActivePath(path: string) {
  return path.replace(/^\/(?:client|admin)(?=\/finance(?:\/|$))/, '')
}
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
    Boolean(roles?.some((r) => r === 'admin' || r === 'management')) || hasAdminAccess(permissions)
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
    if (link.to === '/delivery' && (clientOnly || !flags.lms)) return 'Leistungsnachweise'
    if (lecturerOnly && link.to === '/courses') return 'Meine Kurse'
    if (!clientOnly) return link.label
    if (link.to === '/companies') return 'Mein Unternehmen'
    if (link.to === '/people') return 'Dozenten & Bewertungen'
    if (link.to === '/profile/contracts') return 'Verträge'
    return link.label
  }
  const groups = (flags.academy ? academy : portal)
    .map((group) => ({
      ...group,
      items: group.items.filter((link) => {
        if (!paths.has(link.to)) return false
        if (link.learning && !flags.lms) return false
        if (link.academyAdmin && !academyAdmin) return false
        if (flags.academy && link.to === '/analytics/learning' && isParticipantOnly) return false
        if (roleFiltered) return allowedByRole.has(link.to)
        return !link.any || link.any.some((p) => permissions.includes(p))
      }),
    }))
    .filter((group) => group.items.length > 0)
  const normalizedPath = normalizeActivePath(path)
  const current = groups
    .flatMap((g) => g.items)
    .filter((link) => normalizedPath === link.to || normalizedPath.startsWith(link.to + '/'))
    .sort((a, b) => b.to.length - a.to.length)[0]
  return groups.map((group) => ({
    ...group,
    items: group.items.map((link) => ({
      to: link.to,
      label: labelFor(link),
      icon: link.icon,
      active: link.to === current?.to,
    })),
  }))
}
