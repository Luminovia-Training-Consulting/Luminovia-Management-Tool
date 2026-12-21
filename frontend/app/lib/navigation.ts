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
      { to: '/delivery', label: 'Klassenbuch', icon: BookMarked, learning: true },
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
export function navigation(
  flags: Installation,
  permissions: readonly string[],
  paths: ReadonlySet<string>,
  path: string,
  academyAdmin = false,
) {
  const groups = (flags.academy ? academy : portal)
    .map((group) => ({
      ...group,
      items: group.items.filter(
        (link) =>
          paths.has(link.to) &&
          (!link.learning || flags.lms) &&
          (!link.academyAdmin || academyAdmin) &&
          (!link.any || link.any.some((p) => permissions.includes(p))),
      ),
    }))
    .filter((group) => group.items.length > 0)
  const current = groups
    .flatMap((g) => g.items)
    .filter((link) => path === link.to || path.startsWith(link.to + '/'))
    .sort((a, b) => b.to.length - a.to.length)[0]
  return groups.map((group) => ({
    ...group,
    items: group.items.map(({ to, label, icon }) => ({ to, label, icon, active: to === current?.to })),
  }))
}
