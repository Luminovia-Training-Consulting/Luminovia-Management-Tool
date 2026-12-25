import type { SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { academyBrandingSettings } from '../../shared/branding/academy-branding-schema'
import { academyPublicLogo, academyLogoMaxBytes } from '../../shared/branding/academy-logo-schema'
import { assertCurrent } from './portal-setup'
import { documentEndpoint } from './document-download'
import { requireAdminRoute, type AdminContext } from './admin'
import { validateAvatar } from '../../shared/branding/canonical-png'
import { withReadRetry } from './read-retry'
import { scopedRpc } from './scoped-rpc'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'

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
export async function uploadLogo(
  ctx: AdminContext,
  config: { supabaseUrl: string; supabasePublishableKey: string },
  version: number,
  installation: string | undefined,
  file: File,
) {
  requireAdminRoute(ctx, '/admin/platform/branding')
  if (file.type !== 'image/png' || file.size < 8 || file.size > academyLogoMaxBytes) throw new Error('logo')
  await validateAvatar(new Uint8Array(await file.arrayBuffer()), academyLogoMaxBytes + 1)
  const endpoint = documentEndpoint(config.supabaseUrl)
  endpoint.searchParams.set('mode', 'academy-logo')
  endpoint.searchParams.set('expected_version', String(z.int().nonnegative().parse(version)))
  await assertCurrent(ctx.client, ctx.session)
  const signal = abortSignalAny([ctx.signal, abortSignalTimeout(120000)])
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
export async function clearLogo(ctx: AdminContext, logo: PublicLogo) {
  requireAdminRoute(ctx, '/admin/platform/branding')
  if (!logo.png_base64 || (ctx.academy && ctx.academy.installationId !== logo.installation_id))
    throw new Error('changed')
  const { asset } = checkedBrand(
    null,
    await scopedRpc(ctx, 'clear_academy_public_logo', { p_expected_version: logo.version }),
    logo.installation_id,
  )
  if (!asset || asset.png_base64 !== null || asset.version !== logo.version + 1) throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return asset
}
