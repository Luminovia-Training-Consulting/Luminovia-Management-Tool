import { financeWorkspaceAccess } from '~/lib/finance-routes'
import { hasAdminAccess } from '~/lib/navigation'
import type { DashboardScope } from '~/lib/dashboard'

export type OverviewStaffAction = {
  to: string
  label: string
  shortLabel?: string
  description: string
  icon: string
}

const platformAccess = [
  'mail.settings.manage',
  'announcements.manage',
  'support.manage',
  'audit.read',
  'audit.activity.read',
  'users.manage',
] as const

export function isOverviewGuestOnly(
  rolesLoaded: boolean,
  permissions: readonly string[],
  roles: readonly string[],
): boolean {
  return (
    rolesLoaded &&
    !hasAdminAccess(permissions) &&
    roles.includes('guest') &&
    !roles.some(
      (r) =>
        r === 'admin' ||
        r === 'owner' ||
        r === 'management' ||
        r === 'client' ||
        r === 'lecturer' ||
        r === 'senior_lecturer' ||
        r === 'participant',
    )
  )
}

export function buildOverviewStaffActions(
  perms: readonly string[],
  roles: Parameters<typeof financeWorkspaceAccess>[0],
  scope: DashboardScope | undefined,
): OverviewStaffAction[] {
  const has = (p: string) => perms.includes(p)
  const canManageStaff = Boolean(scope?.manage)
  const canSeeCourses = Boolean(scope?.staff || canManageStaff || has('courses.manage'))
  if (!canManageStaff && !canSeeCourses) return []
  const list: OverviewStaffAction[] = []
  if (canManageStaff && hasAdminAccess(perms)) {
    list.push({
      to: '/admin',
      label: 'Verwaltungsübersicht',
      shortLabel: 'Verwaltung',
      description: 'Zentrale Steuerung für Betrieb und Verzeichnis',
      icon: 'i-lucide-sliders-horizontal',
    })
  }
  if (canSeeCourses) {
    list.push({
      to: '/courses',
      label: 'Kurse & Planung',
      shortLabel: 'Kurse',
      description: 'Aktive, geplante und archivierte Kurse verwalten',
      icon: 'i-lucide-book-open',
    })
  }
  if (!canManageStaff) return list
  if (has('jobs.manage')) {
    list.push(
      {
        to: '/control-center',
        label: 'Leitstand',
        description: 'Tagesbetrieb, offene Anfragen und Kennzahlen',
        icon: 'i-lucide-gauge',
      },
      {
        to: '/job-board',
        label: 'Auftragsverwaltung',
        shortLabel: 'Aufträge',
        description: 'Offene, geplante und überfällige Aufträge steuern',
        icon: 'i-lucide-columns-3',
      },
    )
  }
  list.push({
    to: '/changes',
    label: 'Änderungsanträge',
    shortLabel: 'Änderungen',
    description: 'Termin- und Honoraränderungen abstimmen',
    icon: 'i-lucide-arrow-left-right',
  })
  if (has('courses.manage')) {
    list.push({
      to: '/workbench',
      label: 'Aufgaben & Nachbereitung',
      shortLabel: 'Aufgaben',
      description: 'Zentrale Aufgaben, Eskalationen und Kursabschlüsse',
      icon: 'i-lucide-list-todo',
    })
  }
  if (has('organisations.manage')) {
    list.push({
      to: '/enquiries',
      label: 'Kundenanfragen',
      shortLabel: 'Anfragen',
      description: 'Neue Schulungsanfragen sichten und zuweisen',
      icon: 'i-lucide-inbox',
    })
  }
  if (has('users.manage')) {
    list.push({
      to: '/admin/accounts',
      label: 'Benutzerkonten',
      shortLabel: 'Konten',
      description: 'Rollen, Einladungen und Zugriffe pflegen',
      icon: 'i-lucide-user-cog',
    })
  }
  if (financeWorkspaceAccess(roles, perms).staff.overview) {
    list.push({
      to: '/admin/finance',
      label: 'Finanzverwaltung',
      shortLabel: 'Finanzen',
      description: 'Rechnungen, Auszahlungen und Berichte prüfen',
      icon: 'i-lucide-chart-column',
    })
  }
  if (has('support.manage')) {
    list.push({
      to: '/admin/platform/support',
      label: 'Support-Posteingang',
      shortLabel: 'Support',
      description: 'Support-Tickets bearbeiten und zuweisen',
      icon: 'i-lucide-life-buoy',
    })
  }
  if (platformAccess.some((p) => has(p))) {
    list.push({
      to: '/admin/platform',
      label: 'Plattform & E-Mail',
      shortLabel: 'Plattform',
      description: 'Zustellung, Branding und Systemstatus',
      icon: 'i-lucide-server-cog',
    })
  }
  return list
}
