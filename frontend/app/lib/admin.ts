import { z } from 'zod'
import { financeWorkspaceAccess } from './finance-routes'
import { readProfile, readProfileRoles } from './profile'
import { assertCurrent } from './portal-setup'
import { onClearQueryCache } from './query-cache'
import { scopedRpc, type RequestContext } from './scoped-rpc'

export type AdminContext = RequestContext & {
  roles: readonly string[]
  zone: string
  academy?: { installationId: string; writable: boolean; branding?: boolean }
}
export const areas = {
  operations: 'Betrieb',
  directory: 'Verzeichnis',
  platform: 'Plattform',
  finance: 'Finanzen',
  files: 'Dateien',
}
type Area = keyof typeof areas
export function adminLinks(roles: readonly string[], permissions: readonly string[]) {
  const has = (p: string) => permissions.includes(p)
  const admin = roles.includes('admin') || roles.includes('owner')
  const management = admin || roles.includes('management')
  const finance = financeWorkspaceAccess(roles, permissions).staff
  const jobs = has('jobs.manage')
  const courses = has('courses.manage')
  const organisations = has('organisations.manage')
  const links: { to: string; title: string; area: Area }[] = []
  function add(area: Area, to: string, title: string, enabled: boolean) {
    if (enabled) links.push({ area, to, title })
  }
  add('operations', '/orders', 'Aufträge', jobs)
  add('operations', '/job-board', 'Auftragsübersicht', jobs && management)
  add('operations', '/courses', 'Kurse', courses)
  add('operations', '/courses/exchange', 'Kursimport und Export', courses)
  add('operations', '/readiness', 'Kursvorbereitung', courses || jobs)
  add('operations', '/templates', 'Kursvorlagen', courses)
  add('operations', '/topics', 'Expertisen', has('taxonomy.manage'))
  add('operations', '/workbench', 'Aufgaben', courses)
  add('operations', '/control-center', 'Leitstand', jobs)
  add('operations', '/enquiries', 'Anfragen', management && organisations)
  add('operations', '/changes', 'Änderungsanträge', management)
  add('directory', '/admin/accounts', 'Konten und Rollen', has('users.manage'))
  add('directory', '/people', 'Personen', management)
  add('directory', '/admin/clients', 'Unternehmen', organisations)
  add('directory', '/admin/lecturer-blocks', 'Dozentensperren', has('organisations.manage'))
  add('directory', '/admin/contracts', 'Verträge', has('contracts.manage'))
  add('finance', '/admin/finance', 'Finanzübersicht', finance.overview)
  add('finance', '/admin/finance/incoming', 'Rechnungseingang', finance.incoming)
  add('finance', '/admin/finance/analytics', 'Auswertungen', finance.analytics)
  add('files', '/admin/files', 'Dateibibliothek', jobs || courses)
  add('platform', '/admin/audit', 'Aktivitätsprotokoll', has('audit.read') || has('audit.activity.read'))
  add('platform', '/admin/mail', 'E-Mail und Zustellung', has('mail.settings.manage'))
  add('operations', '/admin/assignment-customer', 'Kundendaten bei Aufträgen', has('jobs.manage'))
  add('platform', '/admin/deletions', 'Löschvorgänge', admin && has('users.manage'))
  add(
    'platform',
    '/admin/platform/json',
    'JSON-Import und Export',
    management &&
      (jobs ||
        courses ||
        organisations ||
        has('taxonomy.manage') ||
        has('finance.gross.read') ||
        has('announcements.manage')),
  )
  add('platform', '/admin/platform/lms', 'Lernplattform', admin)
  add('platform', '/admin/platform/system', 'System, Speicher & Releases', admin)
  add('platform', '/admin/platform/branding', 'Erscheinungsbild', admin)
  add('platform', '/admin/white-label', 'White-Label-Einrichtung', admin)
  add('platform', '/admin/platform/support', 'Support', has('support.manage'))
  add('platform', '/admin/announcements', 'Ankündigungen', has('announcements.manage'))
  add('platform', '/api', 'API & Integrationen', admin)
  return links
}

export function requireAdminRoute(ctx: AdminContext, route: string) {
  // Dedicated installations authorize these reads through the scoped Rust
  // services. Internal directory roles are unavailable in that edition.
  if (ctx.academy) {
    if (
      route === '/admin/platform/branding' &&
      ctx.academy.branding &&
      ctx.academy.writable &&
      ctx.academy.installationId
    )
      return
    if (ctx.academy.installationId && (route === '/admin/audit' || route === '/admin/mail')) return
    throw new Error('denied')
  }
  if (!adminLinks(ctx.roles, ctx.permissions).some((link) => link.to === route)) throw new Error('denied')
}
export const brandColorPresets = [
  { label: 'Indigo', value: '#4f46e5' },
  { label: 'Ozean', value: '#0284c7' },
  { label: 'Smaragd', value: '#059669' },
  { label: 'Bernstein', value: '#d97706' },
  { label: 'Beere', value: '#be185d' },
  { label: 'Schiefer', value: '#334155' },
] as const

let cachedZoneEntry: { userId: string; zone: string; at: number } | undefined
const cachedAdminEntries = new Map<
  string,
  { userId: string; roles: readonly string[]; zone: string; at: number }
>()
const ZONE_CACHE_TTL_MS = 60_000

function adminCacheKey(userId: string, permissions: readonly string[]) {
  return `${userId.length}:${userId}::${permissions.join(',')}`
}

export function clearCachedAdmin(userId?: string) {
  if (!userId) {
    cachedZoneEntry = undefined
    cachedAdminEntries.clear()
    return
  }
  if (cachedZoneEntry?.userId === userId) cachedZoneEntry = undefined
  for (const [key, entry] of cachedAdminEntries) {
    if (entry.userId === userId) cachedAdminEntries.delete(key)
  }
}

onClearQueryCache(() => {
  clearCachedAdmin()
})

export function peekCachedAdmin(
  userId: string,
  permissions: readonly string[],
): { roles: readonly string[]; zone: string } | undefined {
  const key = adminCacheKey(userId, permissions)
  const entry = cachedAdminEntries.get(key)
  if (!entry) return undefined
  if (Date.now() - entry.at >= ZONE_CACHE_TTL_MS) {
    cachedAdminEntries.delete(key)
    return undefined
  }
  return { roles: entry.roles, zone: entry.zone }
}

export function setCachedAdmin(
  userId: string,
  permissions: readonly string[],
  roles: readonly string[],
  zone: string,
) {
  const at = Date.now()
  cachedZoneEntry = { userId, zone, at }
  cachedAdminEntries.set(adminCacheKey(userId, permissions), { userId, roles, zone, at })
}

export async function activeAdmin(ctx: RequestContext, cachedRoles?: readonly string[]) {
  await assertCurrent(ctx.client, ctx.session)
  const userId = ctx.session.user.id
  const now = Date.now()
  const zoneHit =
    cachedZoneEntry && cachedZoneEntry.userId === userId && now - cachedZoneEntry.at < ZONE_CACHE_TTL_MS
      ? cachedZoneEntry.zone
      : undefined
  const [roles, profileZone] = await Promise.all([
    cachedRoles ? Promise.resolve(cachedRoles) : readProfileRoles(ctx.client, ctx.session, ctx.signal),
    zoneHit
      ? Promise.resolve(zoneHit)
      : readProfile(ctx.client, ctx.session, ctx.signal).then((profile) => {
          const resolved = profile.time_zone ?? 'Europe/Berlin'
          cachedZoneEntry = { userId, zone: resolved, at: Date.now() }
          return resolved
        }),
  ])
  ctx.signal.throwIfAborted()
  await assertCurrent(ctx.client, ctx.session)
  setCachedAdmin(userId, ctx.permissions, roles, profileZone)
  return { ...ctx, roles, zone: profileZone }
}
export function adminFailure(cause: unknown) {
  const result = z
    .object({ code: z.string().optional(), status: z.number().optional(), message: z.string().optional() })
    .safeParse(cause).data
  return result?.code === '42501' || result?.status === 403 || result?.message === 'denied'
    ? ('denied' as const)
    : ('unavailable' as const)
}
const settings = z.object({ enabled: z.boolean(), version: z.int().nonnegative() })
export type LmsSetting = z.infer<typeof settings>
export async function readLmsSetting(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/platform/lms')
  return settings.parse(await scopedRpc(ctx, 'platform_lms_settings'))
}
export async function updateLmsSetting(ctx: AdminContext, previous: LmsSetting) {
  requireAdminRoute(ctx, '/admin/platform/lms')
  const saved = settings.parse(
    await scopedRpc(ctx, 'set_platform_lms_enabled', {
      p_enabled: !previous.enabled,
      p_expected_version: previous.version,
    }),
  )
  if (saved.enabled === previous.enabled || saved.version !== previous.version + 1) throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  return saved
}
