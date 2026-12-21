export const financeRoots = {
  personal: '/finance',
  company: '/client/finance',
  staff: '/admin/finance',
} as const

export type FinanceScope = keyof typeof financeRoots

export function financeWorkspaceAccess(
  roles: readonly string[] | undefined,
  permissions: readonly string[] | undefined,
) {
  const teaching = roles?.some((role) => role === 'lecturer' || role === 'senior_lecturer') ?? false
  const company = roles?.includes('client') ?? false
  const management = roles?.some((role) => role === 'admin' || role === 'management') ?? false
  const can = (permission: string) => permissions?.includes(permission) ?? false
  const overview = management && (can('finance.manage') || can('finance.gross.read'))
  const analytics = management && (can('finance.manage') || can('jobs.manage'))
  const incoming =
    can('finance.gross.read') ||
    (roles?.includes('management') === true && can('jobs.manage') && can('organisations.manage'))

  return {
    personal: {
      overview: teaching,
      accounting: teaching,
      incoming: false,
      exports: teaching,
      analytics: teaching,
      learning: teaching,
    },
    company: {
      overview: false,
      accounting: company,
      incoming: false,
      exports: company,
      analytics: company,
      learning: company,
    },
    staff: {
      overview,
      accounting: overview,
      incoming,
      exports: overview,
      analytics,
      lecturerFinance: management && can('finance.manage'),
      learning: management && (analytics || can('courses.manage')),
    },
  }
}

export const financeSections = {
  overview: '',
  accounting: '/accounting',
  exports: '/exports',
  incoming: '/incoming',
  analytics: '/analytics',
  learning: '/analytics/learning',
} as const
export type FinanceSection = keyof typeof financeSections
export type FinanceRequest = (name: string, args?: Record<string, unknown>) => Promise<unknown>
export function financeRoute(
  path: string,
  roles: string[],
  permissions: readonly string[],
  requested?: unknown,
): { scope: FinanceScope; section: FinanceSection; redirect?: string } | null {
  const scope: FinanceScope = path.startsWith('/client/')
    ? 'company'
    : path.startsWith('/admin/')
      ? 'staff'
      : 'personal'
  const section =
    scope === 'company' && path === financeRoots.company
      ? 'accounting'
      : (Object.keys(financeSections) as FinanceSection[]).find(
          (key) => path === financeRoots[scope] + financeSections[key],
        )
  if (!section) return null
  const access = financeWorkspaceAccess(roles, permissions)
  if (
    scope === 'personal' &&
    (section === 'analytics' || section === 'learning') &&
    (requested === 'staff' || requested === 'company')
  ) {
    if (!access[requested][section]) return null
    return { scope: requested, section, redirect: financeRoots[requested] + financeSections[section] }
  }
  if (access[scope][section]) return { scope, section }
  if (scope === 'personal') {
    const fallback = access.staff[section] ? 'staff' : access.company[section] ? 'company' : null
    if (fallback)
      return { scope: fallback, section, redirect: financeRoots[fallback] + financeSections[section] }
  }
  return null
}
