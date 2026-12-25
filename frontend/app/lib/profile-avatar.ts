import type { ProfileAvatarInput, SetProfileAvatarInput } from '../../shared/generated/rust'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { isTransientReadError, withReadRetry } from './read-retry'
import { scopedReadRpc, scopedRpc, type RequestContext } from './scoped-rpc'
import { documentEndpoint } from './document-download'
import { uploadDocument } from './document-upload'
import { prepareAvatar } from '../../shared/branding/avatar-image'
import { validateAvatar, LEGACY_MAX_AVATAR_SIZE } from '../../shared/branding/canonical-png'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
import { safeRandomUuid } from './random-uuid'
export type { ProfileAvatarInput, SetProfileAvatarInput }
type Config = { supabaseUrl: string; supabasePublishableKey: string }
const selection = z.object({ version_id: z.uuid(), updated_at: z.iso.datetime({ offset: true }) }).nullable()
export async function avatarVersion(ctx: RequestContext) {
  const row = selection.parse(await scopedReadRpc(ctx, 'profile_avatar', { p_user_id: ctx.session.user.id }))
  return row?.version_id ?? null
}
export async function readAvatar(ctx: RequestContext, config: Config, id: string) {
  const signal = abortSignalAny([ctx.signal, abortSignalTimeout(15000)])
  await assertCurrent(ctx.client, ctx.session)
  const validId = z.uuid().parse(id)
  const response = await withReadRetry(
    async () => {
      const res = await fetch(documentEndpoint(config.supabaseUrl), {
        method: 'POST',
        headers: {
          Authorization: 'Bearer ' + ctx.session.access_token,
          apikey: config.supabasePublishableKey,
          'Content-Type': 'application/json',
        },
        body: JSON.stringify({ action: 'avatar', user_id: ctx.session.user.id, version_id: validId }),
        signal,
        cache: 'no-store',
        credentials: 'omit',
        redirect: 'error',
      })
      if (!res.ok && isTransientReadError({ status: res.status }, res.status)) {
        throw Object.assign(new Error('avatar'), { status: res.status })
      }
      return res
    },
    { signal },
  )
  if (
    !response.ok ||
    response.headers.get('Content-Type') !== 'image/png' ||
    response.headers.get('X-Avatar-Version') !== id ||
    Number(response.headers.get('Content-Length')) > LEGACY_MAX_AVATAR_SIZE
  )
    throw new Error('avatar')
  const blob = await response.blob()
  if (blob.size > LEGACY_MAX_AVATAR_SIZE) throw new Error('avatar')
  await validateAvatar(new Uint8Array(await blob.arrayBuffer()), LEGACY_MAX_AVATAR_SIZE + 1)
  await assertCurrent(ctx.client, ctx.session)
  signal.throwIfAborted()
  return blob
}
export async function selectAvatar(
  ctx: RequestContext,
  config: Config,
  previous: string | null,
  file?: File,
) {
  if (!file && !previous) throw new Error('missing')
  if ((await avatarVersion(ctx)) !== previous) throw new Error('changed')
  let version: string | null = null
  if (file) {
    const image = await prepareAvatar(file)
    await validateAvatar(new Uint8Array(await image.arrayBuffer()))
    const receipt = await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      { scope: 'personal', kind: 'avatar' },
      image,
      safeRandomUuid(),
      ctx.signal,
    )
    version = receipt.current_version_id
    if ((await avatarVersion(ctx)) !== previous) throw new Error('changed')
  }
  await scopedRpc(ctx, 'set_profile_avatar', { p_version_id: version })
  if ((await avatarVersion(ctx)) !== version) throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
}
