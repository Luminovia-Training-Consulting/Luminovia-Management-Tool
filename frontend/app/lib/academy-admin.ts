import { z } from 'zod'
import type { TemplateContext } from './template-library'
import type { Installation } from './installation'
import { courseRpc } from './course-request'
import { assertCurrent } from './portal-setup'
import {
  academyAdministration,
  academyLicenceReceiptSchema,
  academyOrganisation,
  academyAccountReceipt,
  academyAccountRole,
  academyManagedAccount,
  academyMemberRoles,
  type AcademyAdministration,
  type AcademyAccountRole,
  type AcademyRoleAssignment,
} from './academy-schema'

export const academyLabels: Record<AcademyAccountRole, string> = {
  participant: 'Lernende',
  lecturer: 'Lehrkraft',
  management: 'Kursmanagement',
  client: 'Schulungskoordination',
}
export const scopedRole = (role: AcademyAccountRole) => role === 'participant' || role === 'client'
export type AdminContext = TemplateContext & { flags: Installation | null; directory: AcademyAdministration }
export type Scope = Pick<AcademyRoleAssignment, 'role' | 'organisation_id'>
export type Grants = z.infer<typeof academyMemberRoles>
export type Registration = Scope & {
  display_name: string
  email: string
  mode: 'password' | 'invite'
  password?: string
}
export type Creation =
  | { kind: 'account'; data: Registration }
  | { kind: 'organisation'; name: string; zone: string }
export async function readAcademyAdmin(ctx: TemplateContext, flags: Installation | null) {
  if (!flags?.academy) throw new Error('denied')
  const raw = await courseRpc(ctx, 'academy_administration')
  if (!raw) throw new Error('denied')
  return academyAdministration.parse(raw)
}
export async function readLicence(ctx: TemplateContext, flags: Installation | null) {
  if (!flags?.academy) throw new Error('denied')
  return academyLicenceReceiptSchema.parse(await courseRpc(ctx, 'academy_licence_receipt'))
}
function requireWrite(ctx: AdminContext) {
  if (!ctx.flags?.academy || !ctx.flags.writable || !ctx.directory.can_write) throw new Error('denied')
}
function member(ctx: AdminContext, id: string) {
  const row = ctx.directory.accounts.find((item) => item.id === id)
  if (!ctx.flags?.academy || !row) throw new Error('denied')
  return row
}
function scopeAllowed(ctx: AdminContext, scope: Scope) {
  const role = academyAccountRole.parse(scope.role)
  if (role === 'management' && !ctx.directory.can_create_management) throw new Error('denied')
  if (
    scopedRole(role)
      ? !ctx.directory.organisations.some((o) => o.id === scope.organisation_id)
      : scope.organisation_id !== null
  )
    throw new Error('denied')
}
export async function changeAccount(ctx: AdminContext, id: string, kind: 'active' | 'management') {
  requireWrite(ctx)
  const row = member(ctx, id)
  if (id === ctx.session.user.id || !(kind === 'active' ? row.can_set_active : row.can_set_management))
    throw new Error('denied')
  const updated = academyManagedAccount.parse(
    await (kind === 'active'
      ? courseRpc(ctx, 'academy_set_member_active', {
          p_user_id: id,
          p_active: !row.active,
          p_expected_active: row.active,
        })
      : courseRpc(ctx, 'academy_set_management', {
          p_user_id: id,
          p_enabled: !row.management_delegated,
          p_expected_version: row.management_version,
        })),
  )
  if (
    updated.id !== id ||
    (kind === 'active'
      ? updated.active === row.active
      : updated.management_delegated === row.management_delegated)
  )
    throw new Error('unconfirmed')
  return updated
}
export async function readGrants(ctx: AdminContext, id: string) {
  member(ctx, id)
  if (!ctx.directory.can_create_management) throw new Error('denied')
  return academyMemberRoles.parse(await courseRpc(ctx, 'academy_member_roles', { p_user_id: id }))
}
export function assigned(grants: Grants, scope: Scope) {
  return grants.roles.some(
    (item) => item.role === scope.role && item.organisation_id === scope.organisation_id,
  )
}
export async function changeGrant(
  ctx: AdminContext,
  id: string,
  grants: Grants,
  scope: Scope,
  enabled: boolean,
) {
  requireWrite(ctx)
  member(ctx, id)
  if (
    !ctx.directory.can_create_management ||
    !grants.can_write ||
    assigned(grants, scope) === enabled ||
    (enabled ? !grants.can_grant : grants.roles.length <= 1)
  )
    throw new Error('denied')
  if (enabled) scopeAllowed(ctx, scope)
  const updated = academyMemberRoles.parse(
    await courseRpc(ctx, 'academy_set_member_role', {
      p_user_id: id,
      p_role: scope.role,
      p_organisation_id: scope.organisation_id,
      p_enabled: enabled,
      p_expected_revision: grants.revision,
    }),
  )
  if (assigned(updated, scope) !== enabled) throw new Error('unconfirmed')
  return updated
}
export async function createAcademyEntry(ctx: AdminContext, requestId: string, entry: Creation) {
  requireWrite(ctx)
  const key = z.uuid().parse(requestId)
  if (entry.kind === 'organisation') {
    const zone = z.string().trim().min(1).max(80).parse(entry.zone)
    try {
      new Intl.DateTimeFormat('de', { timeZone: zone })
    } catch {
      throw new Error('invalid_zone')
    }
    academyOrganisation.parse(
      await courseRpc(ctx, 'academy_create_organisation', {
        p_request_id: key,
        p_name: z.string().trim().min(1).max(200).parse(entry.name),
        p_time_zone: zone,
      }),
    )
    return 'Organisation angelegt.'
  }
  const data = entry.data
  scopeAllowed(ctx, data)
  const mode = z.enum(['password', 'invite']).parse(data.mode)
  const body = {
    idempotency_key: key,
    display_name: z.string().trim().min(1).max(120).parse(data.display_name),
    email: z.email().max(254).parse(data.email.trim()),
    role: data.role,
    organisation_id: data.organisation_id,
    mode,
    ...(mode === 'password' ? { password: z.string().min(8).max(128).parse(data.password) } : {}),
  }
  const { client, session, signal } = ctx
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const response = await client.functions.invoke('accounts/v1/academy/users', {
    method: 'POST',
    signal,
    headers: { Authorization: 'Bearer ' + session.access_token },
    body,
  })
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
  if (response.error) {
    const payload = await response.error.context
      ?.clone?.()
      .json()
      .catch(() => null)
    throw new Error(
      payload?.status === 'in_progress'
        ? 'in_progress'
        : typeof payload?.error === 'string'
          ? payload.error
          : 'unconfirmed',
    )
  }
  const receipt = academyAccountReceipt.parse(response.data)
  if (receipt.status === 'in_progress') throw new Error('in_progress')
  if (receipt.access_email === 'failed')
    return 'Konto angelegt. Der E-Mail-Versand ist fehlgeschlagen. Bitte die Zustellung prüfen.'
  return receipt.access_email === 'requested' ? 'Konto angelegt. Versand angefordert.' : 'Konto angelegt.'
}
export function creationError(error: unknown) {
  if (error instanceof z.ZodError) return 'Bitte Eingaben und E-Mail-Adresse prüfen.'
  const code =
    error && typeof error === 'object' && 'code' in error
      ? error.code
      : error instanceof Error
        ? error.message
        : ''
  switch (code) {
    case 'in_progress':
      return 'Wird bearbeitet. Mit denselben Angaben erneut absenden, um den Status zu prüfen.'
    case 'invalid_zone':
      return 'Unbekannte Zeitzone. Bitte einen IANA-Namen wie Europe/Berlin verwenden.'
    case 'academy_seat_limit':
      return 'Alle lizenzierten Kontoplätze sind belegt.'
    case 'invitations_disabled':
      return 'Der Einladungsversand ist noch nicht eingerichtet.'
    case '22023':
    case 'invalid_request':
      return 'Bitte Eingaben prüfen.'
    case '42501':
    case 'permission_required':
    case 'denied':
      return 'Für diese Änderung fehlt die Berechtigung.'
    case 'PT409':
    case 'creation_conflict':
      return 'Konflikt mit einem bestehenden Eintrag. Bitte den Stand aktualisieren.'
    default:
      return 'Keine Bestätigung erhalten. Unverändert erneut senden oder den Stand aktualisieren.'
  }
}
