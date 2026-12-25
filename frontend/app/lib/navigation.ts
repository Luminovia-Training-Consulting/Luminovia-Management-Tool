import { pickText, type AppLocale } from './i18n'
import type { Installation } from './installation'
import { financeWorkspaceAccess } from './finance-routes'
import type { Tone } from './tones'

type Page = {
  to: string
  label: string
  labelEn?: string
  icon: string
  any?: readonly string[]
  learning?: boolean
  academyAdmin?: boolean
  /** Further route prefixes that keep this entry highlighted. */
  also?: readonly string[]
  finance?: 'personal' | 'company' | 'staff'
}
type Group = { id: string; label: string; labelEn?: string; tone: Tone; items: Page[] }

export function navLabel(item: { label: string; labelEn?: string }, locale: AppLocale = 'de'): string {
  return locale === 'en' && item.labelEn ? item.labelEn : item.label
}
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
    id: 'workspace',
    label: 'Arbeitsbereich',
    labelEn: 'Workspace',
    tone: 'blue',
    items: [
      { to: '/', label: 'Übersicht', labelEn: 'Overview', icon: 'i-lucide-layout-dashboard' },
      { to: '/calendar', label: 'Kalender', labelEn: 'Calendar', icon: 'i-lucide-calendar-days' },
      {
        to: '/courses',
        label: 'Kurse',
        labelEn: 'Courses',
        icon: 'i-lucide-book-open',
        also: ['/courses/exchange'],
      },
      { to: '/templates', label: 'Vorlagen', labelEn: 'Templates', icon: 'i-lucide-files' },
      { to: '/jobs', label: 'Stellenbörse', labelEn: 'Job board', icon: 'i-lucide-briefcase-business' },
      {
        to: '/communication',
        label: 'Kommunikation',
        labelEn: 'Communication',
        icon: 'i-lucide-messages-square',
        also: ['/chat', '/chats', '/announcements'],
      },
    ],
  },
  {
    id: 'teaching',
    label: 'Unterricht',
    labelEn: 'Teaching',
    tone: 'mint',
    items: [
      {
        to: '/readiness',
        label: 'Kursvorbereitung',
        labelEn: 'Course readiness',
        icon: 'i-lucide-list-checks',
      },
      {
        to: '/lms',
        label: 'Lernplattform',
        labelEn: 'Learning platform',
        icon: 'i-lucide-graduation-cap',
        learning: true,
      },
      {
        to: '/delivery',
        label: 'Klassenbuch',
        labelEn: 'Class register',
        icon: 'i-lucide-book-marked',
        learning: true,
      },
      { to: '/my-reviews', label: 'Meine Bewertungen', labelEn: 'My reviews', icon: 'i-lucide-star' },
    ],
  },
  {
    id: 'orders-finance',
    label: 'Aufträge & Finanzen',
    labelEn: 'Orders & Finance',
    tone: 'yellow',
    items: [
      {
        to: '/orders',
        label: 'Bestätigte Aufträge',
        labelEn: 'Confirmed orders',
        icon: 'i-lucide-clipboard-check',
        also: ['/changes'],
      },
      {
        to: '/finance',
        label: 'Meine Finanzen',
        labelEn: 'My finance',
        icon: 'i-lucide-wallet',
        finance: 'personal',
      },
      {
        to: '/client/finance',
        label: 'Unternehmensfinanzen',
        labelEn: 'Company finance',
        icon: 'i-lucide-building-2',
        finance: 'company',
      },
    ],
  },
  {
    id: 'admin',
    label: 'Verwaltung',
    labelEn: 'Administration',
    tone: 'lilac',
    items: [
      {
        to: '/admin',
        label: 'Verwaltungsübersicht',
        labelEn: 'Admin overview',
        icon: 'i-lucide-sliders-horizontal',
        any: adminAccess,
        also: [
          '/topics',
          '/people',
          '/enquiries',
          '/admin/contracts',
          '/contracts',
          '/admin/lecturer-blocks',
          '/admin/assignment-customer',
          '/admin/files',
          '/admin/clients',
          '/admin/operations',
          '/admin/directory',
        ],
      },
      {
        to: '/workbench',
        label: 'Aufgaben',
        labelEn: 'Tasks',
        icon: 'i-lucide-list-todo',
        any: ['courses.manage'],
        learning: true,
      },
      {
        to: '/control-center',
        label: 'Leitstand',
        labelEn: 'Control center',
        icon: 'i-lucide-gauge',
        any: ['jobs.manage'],
      },
      {
        to: '/admin/accounts',
        label: 'Benutzerkonten',
        labelEn: 'User accounts',
        icon: 'i-lucide-user-cog',
        any: ['users.manage'],
      },
      {
        to: '/companies',
        label: 'Unternehmen',
        labelEn: 'Companies',
        icon: 'i-lucide-building-2',
        any: ['organisations.manage'],
      },
      {
        to: '/job-board',
        label: 'Auftragsverwaltung',
        labelEn: 'Job management',
        icon: 'i-lucide-columns-3',
        any: ['jobs.manage'],
      },
      {
        to: '/admin/finance',
        label: 'Finanzverwaltung',
        labelEn: 'Finance administration',
        icon: 'i-lucide-chart-column',
        finance: 'staff',
      },
      {
        to: '/wiki',
        label: 'Wiki',
        labelEn: 'Wiki',
        icon: 'i-lucide-book-open-text',
        any: ['wiki.manage'],
      },
      {
        to: '/admin/platform/support',
        label: 'Support-Posteingang',
        labelEn: 'Support inbox',
        icon: 'i-lucide-inbox',
        any: ['support.manage'],
      },
      {
        to: '/admin/platform',
        label: 'Plattform & E-Mail',
        labelEn: 'Platform & Mail',
        icon: 'i-lucide-server-cog',
        any: platformAccess,
        also: [
          '/admin/mail',
          '/admin/audit',
          '/admin/white-label',
          '/admin/deletions',
          '/admin/platform/system',
          '/admin/platform/lms',
          '/admin/platform/branding',
          '/admin/platform/json',
          '/admin/announcements',
          '/api',
        ],
      },
    ],
  },
]
const academy: Group[] = [
  {
    id: 'learning',
    label: 'Lernen',
    labelEn: 'Learning',
    tone: 'sky',
    items: [
      { to: '/learning', label: 'Meine Kurse', labelEn: 'My courses', icon: 'i-lucide-library' },
      { to: '/timetable', label: 'Stundenplan', labelEn: 'Timetable', icon: 'i-lucide-calendar-days' },
      {
        to: '/analytics/learning',
        label: 'Lernfortschritt',
        labelEn: 'Learning progress',
        icon: 'i-lucide-book-open-check',
        also: [
          '/finance/analytics/learning',
          '/admin/finance/analytics/learning',
          '/client/finance/analytics/learning',
        ],
      },
      { to: '/settings', label: 'Einstellungen', labelEn: 'Settings', icon: 'i-lucide-settings-2' },
      {
        to: '/support/access',
        label: 'Supportzugriff',
        labelEn: 'Support access',
        icon: 'i-lucide-life-buoy',
        academyAdmin: true,
      },
      {
        to: '/administration',
        label: 'Verwaltung',
        labelEn: 'Administration',
        icon: 'i-lucide-scroll-text',
        academyAdmin: true,
      },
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
const commonRoleRoutes = new Set(['/', '/calendar', '/communication'])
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
const guestRoutes = new Set(['/', '/profile', '/settings'])
const participantAllowedRoutes = new Set([
  '/',
  '/calendar',
  '/communication',
  '/chat',
  '/notifications',
  '/lms',
  '/my-reviews',
  '/profile',
  '/settings',
  '/search',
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
export function hasAdminAccess(permissions: readonly string[]) {
  return adminAccess.some((p) => permissions.includes(p))
}
/** Enforce role-based route access on internal portal routes for guest-only and participant-only accounts. */
export function roleAllowsRoute(
  flags: Installation,
  permissions: readonly string[],
  roles: readonly string[] | undefined,
  rolesLoaded: boolean,
  path: string,
): boolean {
  if (flags.academy) return true
  const normalized = path.replace(/\/$/, '') || '/'
  const isAdminOrOwner = Boolean(roles?.some((r) => r === 'admin' || r === 'owner'))
  const hasStaffOrAdmin =
    isAdminOrOwner || Boolean(roles?.includes('management')) || hasAdminAccess(permissions)
  if (hasStaffOrAdmin || !rolesLoaded) return true
  const isClient = Boolean(roles?.includes('client'))
  const isLecturer = Boolean(roles?.some((r) => r === 'lecturer' || r === 'senior_lecturer'))
  const isParticipant = Boolean(roles?.includes('participant'))
  const isGuest = !isClient && !isLecturer && !isParticipant && Boolean(roles?.includes('guest'))
  if (isGuest) return guestRoutes.has(normalized)
  if (isParticipant && !isClient && !isLecturer) {
    return (
      participantAllowedRoutes.has(normalized) ||
      normalized.startsWith('/lms/') ||
      normalized.startsWith('/chat/') ||
      normalized.startsWith('/notifications/')
    )
  }
  return true
}
export function navigation(
  flags: Installation,
  permissions: readonly string[],
  paths: ReadonlySet<string>,
  path: string,
  academyAdmin = false,
  roles?: readonly string[],
  rolesLoaded = true,
  locale: AppLocale = 'de',
) {
  const isAdminOrOwner = Boolean(roles?.some((r) => r === 'admin' || r === 'owner'))
  const hasStaffOrAdmin =
    isAdminOrOwner || Boolean(roles?.includes('management')) || hasAdminAccess(permissions)
  const isClient = Boolean(roles?.includes('client'))
  const isLecturer = Boolean(roles?.some((r) => r === 'lecturer' || r === 'senior_lecturer'))
  const isParticipant = Boolean(roles?.includes('participant'))
  const isGuest =
    !hasStaffOrAdmin && !isClient && !isLecturer && !isParticipant && Boolean(roles?.includes('guest'))
  const isParticipantOnly = isParticipant && !isClient && !isLecturer && !hasStaffOrAdmin && !academyAdmin
  const waitingForRoles = !flags.academy && !hasStaffOrAdmin && !rolesLoaded
  const roleFiltered =
    waitingForRoles ||
    (!flags.academy &&
      Boolean(roles?.length) &&
      !hasStaffOrAdmin &&
      (isClient || isLecturer || isParticipant || isGuest))
  const allowedByRole = new Set(isGuest ? guestRoutes : commonRoleRoutes)
  if (!waitingForRoles && roleFiltered && !isGuest) {
    if (isClient) for (const route of clientRoutes) allowedByRole.add(route)
    if (isLecturer) for (const route of lecturerRoutes) allowedByRole.add(route)
    if (isParticipant) for (const route of participantRoutes) allowedByRole.add(route)
  }
  const clientOnly = !waitingForRoles && roleFiltered && isClient && !isLecturer
  const lecturerOnly = !waitingForRoles && roleFiltered && isLecturer && !isClient
  const labelFor = (link: Page) => {
    if (lecturerOnly && link.to === '/courses') return pickText(locale, 'Meine Kurse', 'My courses')
    if (clientOnly && link.to === '/companies') return pickText(locale, 'Mein Unternehmen', 'My company')
    return navLabel(link, locale)
  }
  const finance = financeWorkspaceAccess(roles, permissions)
  const financeOpen = (scope: NonNullable<Page['finance']>) =>
    scope === 'personal'
      ? finance.personal.overview
      : scope === 'company'
        ? finance.company.accounting
        : finance.staff.overview || finance.staff.analytics || finance.staff.incoming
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
        if (
          link.to === '/orders' &&
          !isLecturer &&
          !isAdminOrOwner &&
          !roles?.includes('management') &&
          !permissions.includes('jobs.manage')
        )
          return false
        if (roleFiltered)
          return (
            allowedByRole.has(link.to) ||
            (!isGuest && link.to === '/wiki' && permissions.includes('wiki.manage'))
          )
        if (isAdminOrOwner && (link.to === '/admin' || link.to === '/admin/platform')) return true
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
    id: group.id,
    label: navLabel(group, locale),
    tone: group.tone,
    items: group.items.map((link) => ({
      to:
        link.finance === 'staff' && !finance.staff.overview
          ? finance.staff.analytics
            ? '/admin/finance/analytics'
            : '/admin/finance/incoming'
          : link.to,
      label: labelFor(link),
      icon: link.icon,
      active: link.to === current?.to,
    })),
  }))
}

/** Pinned footer navigation items rendered below the scrollable group list. */
export function footerNavigation(
  flags: Installation,
  paths: ReadonlySet<string>,
  path: string,
  locale: AppLocale = 'de',
) {
  if (!paths.has('/assistance') || !editionAllows(flags, '/assistance')) return []
  const normalized = path.replace(/\/$/, '') || '/'
  const isSupportRoute =
    normalized === '/assistance' ||
    normalized.startsWith('/assistance/') ||
    normalized === '/help' ||
    normalized.startsWith('/help/') ||
    normalized === '/support' ||
    (normalized.startsWith('/support/') && !normalized.startsWith('/support/access'))
  return [
    {
      to: '/assistance',
      label: pickText(locale, 'Hilfe & Support', 'Help & Support'),
      icon: 'i-lucide-life-buoy',
      active: isSupportRoute,
    },
  ]
}

/** Headings for routes that are reachable from hubs or the header but have no sidebar entry of their own. */
const routeTitles: readonly (readonly [string, string, string])[] = [
  ['/search', 'Suche', 'Search'],
  ['/notifications', 'Benachrichtigungen', 'Notifications'],
  ['/announcements', 'Ankündigungen', 'Announcements'],
  ['/chat', 'Chats', 'Chats'],
  ['/chats/forum', 'Forum', 'Forum'],
  ['/wiki', 'Wiki', 'Wiki'],
  ['/assistance', 'Hilfe & Support', 'Help & Support'],
  ['/help', 'Hilfekatalog', 'Help catalogue'],
  ['/support', 'Meine Tickets', 'My tickets'],
  ['/support/access', 'Supportzugriff', 'Support access'],
  ['/changes', 'Auftragsänderungen', 'Order changes'],
  ['/profile', 'Mein Profil', 'My profile'],
  ['/profile/contracts', 'Meine Verträge', 'My contracts'],
  ['/files', 'Meine Dateien', 'My files'],
  ['/settings', 'Einstellungen', 'Settings'],
  ['/topics', 'Expertisen', 'Topics'],
  ['/people', 'Personen', 'People'],
  ['/enquiries', 'Kundenanfragen', 'Customer enquiries'],
  ['/contracts', 'Verträge verwalten', 'Manage contracts'],
  ['/admin/contracts', 'Verträge verwalten', 'Manage contracts'],
  ['/courses/exchange', 'Kursimport und Export', 'Course import and export'],
  ['/admin/audit', 'Aktivitätsprotokoll', 'Activity log'],
  ['/admin/mail', 'E-Mail & Zustellung', 'Mail & delivery'],
  ['/admin/platform', 'Plattform & E-Mail', 'Platform & Mail'],
  ['/admin/platform/lms', 'Lernplattform', 'Learning platform'],
  ['/admin/platform/system', 'System, Speicher & Releases', 'System, storage & releases'],
  ['/admin/platform/branding', 'Erscheinungsbild', 'Branding'],
  ['/admin/platform/json', 'JSON-Import und Export', 'JSON import and export'],
  ['/admin/platform/support', 'Support-Posteingang', 'Support inbox'],
  ['/admin/white-label', 'White-Label-Einrichtung', 'White-label setup'],
  ['/admin/deletions', 'Löschvorgänge', 'Deletions'],
  ['/admin/announcements', 'Ankündigungen verwalten', 'Manage announcements'],
  ['/admin/lecturer-blocks', 'Dozentensperren', 'Lecturer blocks'],
  ['/admin/assignment-customer', 'Kundendaten bei Aufträgen', 'Order customer data'],
  ['/admin/files', 'Dateibibliothek', 'File library'],
  ['/admin/clients', 'Unternehmen', 'Companies'],
  ['/admin/operations', 'Betrieb', 'Operations'],
  ['/admin/directory', 'Verzeichnis', 'Directory'],
  ['/finance', 'Meine Finanzen', 'My finance'],
  ['/analytics/learning', 'Lernfortschritt', 'Learning progress'],
  ['/finance/analytics/learning', 'Lernfortschritt', 'Learning progress'],
  ['/admin/finance/analytics/learning', 'Lernfortschritt', 'Learning progress'],
  ['/client/finance/analytics/learning', 'Lernfortschritt', 'Learning progress'],
  ['/client/finance', 'Unternehmensfinanzen', 'Company finance'],
  ['/admin/finance', 'Finanzverwaltung', 'Finance administration'],
  ['/admin/platform/files', 'Dateibibliothek', 'File library'],
  ['/administration/audit', 'Aktivitätsprotokoll', 'Activity log'],
  ['/administration/mail', 'E-Mail-Verwaltung', 'Mail administration'],
  ['/api', 'API', 'API'],
  ['/api/docs', 'API-Dokumentation', 'API documentation'],
  ['/api/swagger', 'API-Explorer', 'API explorer'],
  ['/lti/authorize', 'LTI-Autorisierung', 'LTI authorisation'],
  ['/lti/selection', 'LTI-Auswahl', 'LTI selection'],
]

/** Title of a route that is not (or only indirectly) part of the navigation. Longest prefix wins. */
export function routeTitle(path: string, locale: AppLocale = 'de') {
  const match = routeTitles
    .filter(([prefix]) => path === prefix || path.startsWith(prefix + '/'))
    .sort((a, b) => b[0].length - a[0].length)[0]
  return match ? (locale === 'en' ? match[2] : match[1]) : undefined
}

export interface HubRouteEntry {
  to: string
  label: string
  group: string
  icon?: string
}

/** Accessible non-sidebar hub destinations for the command palette, filtered by edition and access. */
export function hubRoutes(
  flags: Installation,
  permissions: readonly string[],
  paths: ReadonlySet<string>,
  academyAdmin = false,
  roles?: readonly string[],
  rolesLoaded = true,
  locale: AppLocale = 'de',
): HubRouteEntry[] {
  const isAdminOrOwner = Boolean(roles?.some((r) => r === 'admin' || r === 'owner'))
  const hasStaffOrAdmin =
    isAdminOrOwner || Boolean(roles?.includes('management')) || hasAdminAccess(permissions)
  const isRestrictedRole =
    !flags.academy &&
    !hasStaffOrAdmin &&
    (!rolesLoaded ||
      Boolean(
        roles?.some(
          (r) =>
            r === 'client' ||
            r === 'lecturer' ||
            r === 'senior_lecturer' ||
            r === 'participant' ||
            r === 'guest',
        ),
      ))
  const canViewContracts =
    hasStaffOrAdmin ||
    Boolean(roles?.some((r) => r === 'client' || r === 'lecturer' || r === 'senior_lecturer'))
  const canViewFiles =
    hasStaffOrAdmin ||
    Boolean(roles?.some((r) => r === 'client' || r === 'lecturer' || r === 'senior_lecturer'))
  const has = (perm: string) => permissions.includes(perm)
  const allow = (to: string) => paths.has(to) && editionAllows(flags, to)
  const accountGroup = pickText(locale, 'Mein Konto', 'My account')
  const moreGroup = pickText(locale, 'Weitere Bereiche', 'More areas')
  const adminGroup = pickText(locale, 'Verwaltung & Hubs', 'Administration & Hubs')
  const items: HubRouteEntry[] = []

  const rolesSettledForHubs = flags.academy || hasStaffOrAdmin || rolesLoaded
  if (!flags.academy) {
    if (allow('/profile'))
      items.push({
        to: '/profile',
        label: pickText(locale, 'Mein Profil', 'My profile'),
        group: accountGroup,
        icon: 'i-lucide-user-round',
      })
    if (allow('/profile/contracts') && canViewContracts)
      items.push({
        to: '/profile/contracts',
        label: pickText(locale, 'Meine Verträge', 'My contracts'),
        group: accountGroup,
        icon: 'i-lucide-file-signature',
      })
    if (allow('/files') && canViewFiles)
      items.push({
        to: '/files',
        label: pickText(locale, 'Meine Dateien', 'My files'),
        group: accountGroup,
        icon: 'i-lucide-folder-open',
      })
    if (allow('/settings'))
      items.push({
        to: '/settings',
        label: pickText(locale, 'Einstellungen', 'Settings'),
        group: accountGroup,
        icon: 'i-lucide-settings-2',
      })
    if (rolesSettledForHubs && allow('/chats/forum'))
      items.push({
        to: '/chats/forum',
        label: 'Forum',
        group: moreGroup,
        icon: 'i-lucide-messages-square',
      })
    if (rolesSettledForHubs && allow('/announcements'))
      items.push({
        to: '/announcements',
        label: pickText(locale, 'Ankündigungen', 'Announcements'),
        group: moreGroup,
        icon: 'i-lucide-megaphone',
      })
  }
  if (rolesSettledForHubs && allow('/assistance'))
    items.push({
      to: '/assistance',
      label: pickText(locale, 'Hilfe & Support', 'Help & Support'),
      group: moreGroup,
      icon: 'i-lucide-life-buoy',
    })
  if (rolesSettledForHubs && allow('/support'))
    items.push({
      to: '/support',
      label: pickText(locale, 'Meine Tickets', 'My tickets'),
      group: moreGroup,
      icon: 'i-lucide-inbox',
    })

  if (!flags.academy && !isRestrictedRole) {
    if (allow('/admin/mail') && (isAdminOrOwner || has('mail.settings.manage')))
      items.push({
        to: '/admin/mail',
        label: pickText(locale, 'E-Mail & Zustellung', 'Mail & delivery'),
        group: adminGroup,
        icon: 'i-lucide-mail',
      })
    if (allow('/admin/audit') && (isAdminOrOwner || has('audit.read') || has('audit.activity.read')))
      items.push({
        to: '/admin/audit',
        label: pickText(locale, 'Aktivitätsprotokoll', 'Activity log'),
        group: adminGroup,
        icon: 'i-lucide-scroll-text',
      })
    if (allow('/enquiries') && (has('jobs.manage') || has('organisations.manage') || has('courses.manage')))
      items.push({
        to: '/enquiries',
        label: pickText(locale, 'Kundenanfragen', 'Customer enquiries'),
        group: adminGroup,
        icon: 'i-lucide-inbox',
      })
    if (allow('/topics') && has('taxonomy.manage'))
      items.push({
        to: '/topics',
        label: pickText(locale, 'Expertisen', 'Topics'),
        group: adminGroup,
        icon: 'i-lucide-tags',
      })
    if (
      allow('/people') &&
      (has('users.manage') || has('courses.manage') || has('jobs.manage') || has('organisations.manage'))
    )
      items.push({
        to: '/people',
        label: pickText(locale, 'Personen', 'People'),
        group: adminGroup,
        icon: 'i-lucide-users-round',
      })
    if (allow('/contracts') && has('contracts.manage'))
      items.push({
        to: '/contracts',
        label: pickText(locale, 'Verträge verwalten', 'Manage contracts'),
        group: adminGroup,
        icon: 'i-lucide-file-signature',
      })
    if (allow('/courses/exchange') && has('courses.manage'))
      items.push({
        to: '/courses/exchange',
        label: pickText(locale, 'Kursimport und Export', 'Course import and export'),
        group: adminGroup,
        icon: 'i-lucide-file-json-2',
      })
  }
  if (allow('/wiki') && !flags.academy && has('wiki.manage')) {
    items.push({
      to: '/wiki',
      label: 'Wiki',
      group: moreGroup,
      icon: 'i-lucide-book-open-text',
    })
  }
  if (allow('/api') && (flags.academy ? academyAdmin : isAdminOrOwner || hasAdminAccess(permissions))) {
    items.push({ to: '/api', label: 'API', group: adminGroup, icon: 'i-lucide-code-2' })
  }
  return items.filter((item) => roleAllowsRoute(flags, permissions, roles, rolesLoaded, item.to))
}

const routeAliases: Readonly<Record<string, string>> = {
  '/lms': '/learning',
  '/finance/analytics/learning': '/analytics/learning',
  '/admin/finance/analytics/learning': '/analytics/learning',
  '/client/finance/analytics/learning': '/analytics/learning',
}

const explicitParents: Readonly<Record<string, { to: string; label: string; labelEn?: string }>> = {
  '/profile/contracts': { to: '/profile', label: 'Mein Profil', labelEn: 'My profile' },
  '/api/docs': { to: '/api', label: 'API' },
  '/api/swagger': { to: '/api', label: 'API' },
  '/help': { to: '/assistance', label: 'Hilfe & Support', labelEn: 'Help & Support' },
  '/support': { to: '/assistance', label: 'Hilfe & Support', labelEn: 'Help & Support' },
}

/** Parent navigation link for nested routes derived from explicit mappings and sidebar `also`/prefix entries. */
export function parentRoute(
  path: string,
  groups: readonly { items: readonly { to: string; label: string; active?: boolean }[] }[],
  locale: AppLocale = 'de',
): { to: string; label: string } | null {
  const normalized = path.replace(/\/$/, '') || '/'
  if (normalized === '/' || normalized === '/support/access') return null
  if (normalized.startsWith('/support/'))
    return { to: '/support', label: pickText(locale, 'Meine Tickets', 'My tickets') }
  const explicit = explicitParents[normalized]
  if (explicit) return { to: explicit.to, label: navLabel(explicit, locale) }
  const active = groups.flatMap((group) => group.items).find((item) => item.active)
  if (!active || active.to === '/' || active.to === normalized) return null
  if (routeAliases[normalized] === active.to) return null
  const currentTitle = routeTitle(normalized, locale)
  if (currentTitle && active.label === currentTitle) return null
  return { to: active.to, label: active.label }
}
