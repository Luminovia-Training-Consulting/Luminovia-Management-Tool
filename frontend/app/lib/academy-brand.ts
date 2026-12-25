import { z } from 'zod'
import type { SupabaseClient } from '@supabase/supabase-js'
import {
  academyWhiteLabelRequest,
  academyWhiteLabelReceipt,
} from '../../shared/branding/academy-white-label-schema'
import {
  academyBrandLinkSettings,
  academyPublicLinkFields,
} from '../../shared/branding/academy-brand-links-schema'
import { academyPwaIcon } from '../../shared/branding/academy-pwa-icon-schema'
import { prepareAcademyPwaImages } from '../../shared/branding/pwa-images'
import { academyBrandColor } from '../../shared/branding/academy-branding-schema'
import { type AdminContext, requireAdminRoute } from './admin'
import { withReadRetry } from './read-retry'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { documentEndpoint } from './document-download'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
export { academyPublicLinkFields }
export type Icon = z.infer<typeof academyPwaIcon>
export type Links = z.infer<typeof academyBrandLinkSettings>
export type BrandDraft = { name: string; short_name: string; theme_color: string } & Record<
  (typeof academyPublicLinkFields)[number][0],
  string
>
function actor(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/platform/branding')
  return z.uuid().parse(ctx.academy?.installationId)
}
export async function brandLinks(client: SupabaseClient, signal: AbortSignal, installation: string) {
  const data = await withReadRetry(
    async () => {
      const { data, error, status } = await client
        .rpc('academy_public_brand_links', {}, { get: true })
        .abortSignal(signal)
      signal.throwIfAborted()
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
  const result = academyBrandLinkSettings.parse(data)
  if (result.installation_id !== installation) throw new Error('changed')
  return result
}
export async function readIcon(ctx: AdminContext) {
  const id = actor(ctx)
  const data = await withReadRetry(
    async () => {
      const { data, error, status } = await ctx.client
        .rpc('academy_pwa_icon', {}, { get: true })
        .abortSignal(ctx.signal)
      ctx.signal.throwIfAborted()
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal: ctx.signal },
  )
  const result = academyPwaIcon.parse(data)
  if (result.installation_id !== id) throw new Error('changed')
  return result
}
export async function publishBrand(
  ctx: AdminContext,
  draft: BrandDraft,
  version: number,
  links: Links,
  packageName: boolean,
) {
  const id = actor(ctx)
  if (id !== links.installation_id) throw new Error('changed')
  const request = academyWhiteLabelRequest.parse({
    p_expected_brand_version: version,
    p_expected_links_version: links.version,
    p_name: packageName ? null : draft.name.trim(),
    p_short_name: packageName ? null : draft.short_name.trim(),
    p_theme_color: packageName ? null : draft.theme_color.trim().toLowerCase(),
    ...Object.fromEntries(academyPublicLinkFields.map(([key]) => ['p_' + key, draft[key].trim() || null])),
  })
  const saved = academyWhiteLabelReceipt.parse(await scopedRpc(ctx, 'save_academy_white_label', request))
  if (
    saved.branding.installation_id !== id ||
    saved.links.installation_id !== id ||
    ![version, version + 1].includes(saved.branding.version) ||
    ![links.version, links.version + 1].includes(saved.links.version) ||
    saved.branding.name !== request.p_name ||
    saved.branding.short_name !== request.p_short_name ||
    saved.branding.theme_color !== request.p_theme_color ||
    academyPublicLinkFields.some(([key]) => saved.links[key] !== request[`p_${key}`])
  )
    throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return saved
}
export async function setIcon(
  ctx: AdminContext,
  config: { supabaseUrl: string; supabasePublishableKey: string },
  current: Icon,
  file?: File,
  color?: string,
) {
  const id = actor(ctx)
  if (current.installation_id !== id) throw new Error('changed')
  let response: unknown
  if (file) {
    const images = await prepareAcademyPwaImages(file, academyBrandColor.parse(color))
    const body = new FormData()
    for (const [name, image] of Object.entries(images)) body.set(name, image, name + '.png')
    const endpoint = documentEndpoint(config.supabaseUrl)
    endpoint.searchParams.set('mode', 'academy-pwa-icon')
    endpoint.searchParams.set('expected_version', String(current.version))
    await assertCurrent(ctx.client, ctx.session)
    const signal = abortSignalAny([ctx.signal, abortSignalTimeout(120000)])
    signal.throwIfAborted()
    const result = await fetch(endpoint, {
      method: 'POST',
      headers: { Authorization: 'Bearer ' + ctx.session.access_token, apikey: config.supabasePublishableKey },
      body,
      signal,
      credentials: 'omit',
      cache: 'no-store',
      redirect: 'error',
    })
    if (!result.ok) throw new Error('upload')
    response = await result.json()
  } else {
    if (!current.custom) throw new Error('changed')
    response = await scopedRpc(ctx, 'clear_academy_pwa_icon', { p_expected_version: current.version })
  }
  const saved = academyPwaIcon.parse(response)
  if (id !== saved.installation_id || saved.version !== current.version + 1 || saved.custom !== !!file)
    throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return saved
}
