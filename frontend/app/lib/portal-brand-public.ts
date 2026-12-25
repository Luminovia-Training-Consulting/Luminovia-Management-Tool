import type { SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { academyBrandingSettings } from '../../shared/branding/academy-branding-schema'
import { academyPublicLogo, academyLogoMaxBytes } from '../../shared/branding/academy-logo-schema'
import { withReadRetry } from './read-retry'

export const brandingSchema = academyBrandingSettings.refine(
  (value) =>
    (value.name === null) === (value.short_name === null) &&
    (value.name === null) === (value.theme_color === null),
)
export type PublicBrand = z.infer<typeof brandingSchema>
export type PublicLogo = z.infer<typeof academyPublicLogo>

export function checkedBrand(branding: unknown, logo: unknown, installation?: string) {
  const appearance = brandingSchema.nullable().parse(branding)
  const asset = academyPublicLogo.nullable().parse(logo)
  const expected = installation ?? appearance?.installation_id ?? asset?.installation_id
  if (
    (appearance && appearance.installation_id !== expected) ||
    (asset && asset.installation_id !== expected)
  )
    throw new Error('installation_changed')
  if (
    asset?.png_base64 &&
    (!asset.png_base64.startsWith('iVBORw0KGgo') || atob(asset.png_base64).length > academyLogoMaxBytes)
  )
    throw new Error('logo')
  return { appearance, asset }
}

export async function readPublicBrand(client: SupabaseClient, signal: AbortSignal, installation?: string) {
  const [branding, logo] = await Promise.all(
    ['academy_public_branding', 'academy_public_logo'].map((name) =>
      withReadRetry(
        async () => {
          const { data, error, status } = await client.rpc(name, {}, { get: true }).abortSignal(signal)
          signal.throwIfAborted()
          if (error) {
            throw typeof error === 'object' && error !== null && status !== undefined
              ? Object.assign(error, { status })
              : error
          }
          return data
        },
        { signal },
      ),
    ),
  )
  return checkedBrand(branding, logo, installation)
}
