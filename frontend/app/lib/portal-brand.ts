import { z } from 'zod'
import { academyLogoMaxBytes } from '../../shared/branding/academy-logo-schema'
import type { AdminContext } from './admin'
import {
  brandingSchema,
  checkedBrand,
  readPublicBrand,
  type PublicBrand,
  type PublicLogo,
} from './portal-brand-public'

export { brandingSchema, checkedBrand, readPublicBrand, type PublicBrand, type PublicLogo }

export async function uploadLogo(
  ctx: AdminContext,
  config: { supabaseUrl: string; supabasePublishableKey: string },
  version: number,
  installation: string | undefined,
  file: File,
) {
  const [
    { requireAdminRoute },
    { validateAvatar },
    { documentEndpoint },
    { assertCurrent },
    { abortSignalAny, abortSignalTimeout },
  ] = await Promise.all([
    import('./admin'),
    import('../../shared/branding/canonical-png'),
    import('./document-download'),
    import('./portal-setup'),
    import('./abort-signal'),
  ])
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
  const [{ requireAdminRoute }, { assertCurrent }, { scopedRpc }] = await Promise.all([
    import('./admin'),
    import('./portal-setup'),
    import('./scoped-rpc'),
  ])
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
