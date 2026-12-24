import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { fetchPortalQuery, invalidatePortalQueries } from './query-client'
import { scopedRpc, type RequestContext } from './scoped-rpc'
import { contactPreferencesSchema, topicPreferencesSchema } from '../../shared/settings/privacy-schema'
export type ContactPrivacy = z.infer<typeof contactPreferencesSchema>
export type TopicPrivacy = z.infer<typeof topicPreferencesSchema>
async function run(ctx: RequestContext, name: string, args?: Record<string, unknown>) {
  const data = await scopedRpc(ctx, name, args)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return data
}
export async function contactPrivacy(ctx: RequestContext, change?: ContactPrivacy) {
  if (!change) {
    return fetchPortalQuery(
      { userId: ctx.session.user.id, key: 'profile-privacy:contact', ttlMs: 30_000, signal: ctx.signal },
      async (signal) =>
        contactPreferencesSchema.parse(await run({ ...ctx, signal }, 'contact_visibility_preferences')),
    )
  }
  const { can_share, email_visible, phone_visible, version } = contactPreferencesSchema.parse(change)
  if (!can_share) throw new Error('denied')
  const result = contactPreferencesSchema.parse(
    await run(ctx, 'save_contact_visibility_preferences', {
      p_payload: { email_visible, phone_visible },
      p_expected_version: version,
    }),
  )
  if (
    result.version <= version ||
    result.email_visible !== email_visible ||
    result.phone_visible !== phone_visible
  )
    throw new Error('changed')
  invalidatePortalQueries('profile-privacy:contact')
  return result
}
export async function topicPrivacy(ctx: RequestContext, change?: TopicPrivacy) {
  if (!change) {
    return fetchPortalQuery(
      { userId: ctx.session.user.id, key: 'profile-privacy:topic', ttlMs: 30_000, signal: ctx.signal },
      async (signal) =>
        topicPreferencesSchema.parse(await run({ ...ctx, signal }, 'profile_topic_preferences')),
    )
  }
  const { can_share, visible, version } = topicPreferencesSchema.parse(change)
  if (!can_share && visible) throw new Error('denied')
  const result = topicPreferencesSchema.parse(
    await run(ctx, 'save_profile_topic_preferences', { p_visible: visible, p_expected_version: version }),
  )
  if (result.version <= version || result.visible !== visible) throw new Error('changed')
  invalidatePortalQueries('profile-privacy:topic')
  return result
}
