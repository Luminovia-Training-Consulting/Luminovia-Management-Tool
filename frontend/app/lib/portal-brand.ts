import type { SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { academyBrandingSettings } from '../../shared/branding/academy-branding-schema'
import { academyPublicLogo, academyLogoMaxBytes } from '../../shared/branding/academy-logo-schema'
import { assertCurrent } from './portal-setup'
import { documentEndpoint } from './document-download'
import { requireAdminRoute, type AdminContext } from './admin'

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
    ['academy_public_branding', 'academy_public_logo'].map(async (name) => {
      const { data, error } = await client.rpc(name, {}, { get: true }).abortSignal(signal)
      signal.throwIfAborted()
      if (error) throw error
      return data
    }),
  )
  return checkedBrand(branding, logo, installation)
}
export async function uploadLogo(
  ctx: AdminContext,
  config: { supabaseUrl: string; supabasePublishableKey: string },
  version: number,
  installation: string | undefined,
  file: File,
) {
  requireAdminRoute(ctx, '/admin/platform/branding')
  if (
    file.type !== 'image/png' ||
    file.size < 8 ||
    file.size > academyLogoMaxBytes ||
    !new Uint8Array(await file.slice(0, 8).arrayBuffer()).every(
      (byte, index) => byte === [137, 80, 78, 71, 13, 10, 26, 10][index],
    )
  )
    throw new Error('logo')
  const endpoint = documentEndpoint(config.supabaseUrl)
  endpoint.searchParams.set('mode', 'academy-logo')
  endpoint.searchParams.set('expected_version', String(z.int().nonnegative().parse(version)))
  await assertCurrent(ctx.client, ctx.session)
  const signal = AbortSignal.any([ctx.signal, AbortSignal.timeout(120000)])
  signal.throwIfAborted()
  const response = await fetch(endpoint, {
    method: 'POST',
    headers: {
      Authorization: 'Bearer ' + ctx.session.access_token,
      apikey: config.supabasePublishableKey,
      'Content-Type': 'image/png',
    },
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal,
    body: file,
  })
  if (!response.ok) throw new Error(response.status === 409 ? 'changed' : 'upload')
  const { asset } = checkedBrand(null, await response.json(), installation)
  if (!asset?.png_base64 || asset.version !== version + 1) throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  signal.throwIfAborted()
  return asset
}
