import { z } from 'zod'
import { academyBrandingRequest } from '../../shared/branding/academy-branding-schema'
import { brandingSchema as brand } from './portal-brand'
import {
  academyCustomerDraftSchema,
  type AcademyCustomerDraft,
} from '../../shared/branding/academy-customer-draft-schema'
import { type AdminContext, requireAdminRoute } from './admin'
import { scopedRpc } from './scoped-rpc'
import { activeCompanies } from './people-management'
import { assertCurrent } from './portal-setup'
export type Brand = z.infer<typeof brand>
export async function readBrand(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/platform/branding')
  return brand.nullable().parse(await scopedRpc(ctx, 'academy_public_branding'))
}
export async function saveBrand(
  ctx: AdminContext,
  current: Brand | null,
  draft: { name: string; short_name: string; theme_color: string },
  confirmation: string,
  installation?: string,
) {
  requireAdminRoute(ctx, '/admin/platform/branding')
  if (confirmation !== draft.name.trim()) throw new Error('confirmation')
  const request = academyBrandingRequest.parse({
    p_expected_version: current?.version ?? 0,
    p_name: draft.name.trim(),
    p_short_name: draft.short_name.trim(),
    p_theme_color: draft.theme_color.trim().toLowerCase(),
  })
  const saved = brand.parse(await scopedRpc(ctx, 'save_academy_public_branding', request))
  if (
    (installation && installation !== saved.installation_id) ||
    (current && current.installation_id !== saved.installation_id) ||
    saved.version !== request.p_expected_version + 1 ||
    saved.name !== request.p_name ||
    saved.short_name !== request.p_short_name ||
    saved.theme_color !== request.p_theme_color
  )
    throw new Error('changed')
  return saved
}
const receipt = z.object({ revision: z.int().nonnegative(), settings: academyCustomerDraftSchema.nullable() })
export type Setup = z.infer<typeof receipt>
export async function customerCompanies(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/white-label')
  return activeCompanies(ctx)
}
export async function readCustomer(ctx: AdminContext, company: string) {
  requireAdminRoute(ctx, '/admin/white-label')
  return receipt.parse(
    await scopedRpc(ctx, 'academy_customer_setup', { p_organisation_id: z.uuid().parse(company) }),
  )
}
export function parseCustomerDraft(text: string) {
  if (text.length > 65536) throw new Error('size')
  return academyCustomerDraftSchema.parse(JSON.parse(text))
}
export async function saveCustomer(
  ctx: AdminContext,
  company: string,
  current: Setup,
  draft: AcademyCustomerDraft,
) {
  requireAdminRoute(ctx, '/admin/white-label')
  const settings = academyCustomerDraftSchema.parse(draft)
  const saved = receipt.parse(
    await scopedRpc(ctx, 'academy_customer_setup', {
      p_organisation_id: z.uuid().parse(company),
      p_expected_revision: current.revision,
      p_settings: settings,
    }),
  )
  if (
    (saved.revision !== current.revision + 1 && saved.revision !== current.revision) ||
    JSON.stringify(saved.settings) !== JSON.stringify(settings)
  )
    throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  return saved
}
