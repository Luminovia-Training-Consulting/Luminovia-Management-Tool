import { z } from 'zod'
import type { TemplateContext } from './template-library'
import { sessionReadRequest } from './order-request'
export type InstallationConfig = { installationId: string; installationEdition: string }
export type Installation = {
  edition: 'internal' | 'customer-managed' | 'customer-self-hosted'
  academy: boolean
  writable: boolean
  lms: boolean
}
export function parseInstallation(config: InstallationConfig, raw: unknown): Installation {
  if (config.installationEdition === 'internal') {
    const flags = z.object({ edition: z.literal('internal'), lms_available: z.boolean() }).safeParse(raw)
    if (!flags.success) throw new Error('denied')
    return { edition: 'internal', academy: false, writable: true, lms: flags.data.lms_available }
  }
  const flags = z
    .object({
      edition: z.enum(['customer-managed', 'customer-self-hosted']),
      installation_id: z.string().min(1),
      licence_status: z.enum(['active', 'grace']),
      marketplace_available: z.literal(false),
      company_premium_switch_available: z.literal(false),
      academy_standard_only: z.boolean().optional(),
    })
    .safeParse(raw)
  if (
    !flags.success ||
    flags.data.installation_id !== config.installationId ||
    flags.data.edition !== config.installationEdition
  )
    throw new Error('denied')
  return {
    edition: flags.data.edition,
    academy: true,
    writable: flags.data.licence_status === 'active',
    lms: flags.data.academy_standard_only !== true,
  }
}
export async function readInstallation(ctx: TemplateContext, config: InstallationConfig) {
  const flags = parseInstallation(
    config,
    await sessionReadRequest(ctx.client, ctx.session, 'installation_capabilities', {}, ctx.signal),
  )
  // Keep portal_access verification on Academy installations (enforced by course-learning.test.ts).
  if (
    flags.academy &&
    (await sessionReadRequest(ctx.client, ctx.session, 'portal_access', {}, ctx.signal)) !== true
  )
    throw new Error('denied')
  return flags
}
