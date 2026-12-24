import { z } from 'zod'
import { applyDocumentLocale, writeStoredLocale } from './i18n'
import { scopedRpc, type RequestContext } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { readProfileRoles } from './profile'
import { cachedRead, invalidateQueryCache } from './query-cache'
import { uiPreferencesSchema, type UiPreferencesPatch } from '../../shared/settings/ui-preferences-schema'
import { dashboardPreferencesSchema, type DashboardPreferences } from '../../shared/settings/personal-schema'
import {
  academyAppearanceSchema,
  academyPersonalSettingsSchema,
} from '../../shared/settings/academy-personal-settings-schema'
import {
  notificationPreferencesSchema,
  deliveryPreferencesSchema,
  attentionSchema,
} from '../../shared/settings/schema'
import { notificationChannelPreferencesSchema } from '../../shared/settings/channel-preferences-schema'
export { deliveryCategories } from '../../shared/settings/channel-preferences-schema'

export type SettingsContext = RequestContext & { academy: boolean; writable: boolean }
export type Appearance = z.infer<typeof academyAppearanceSchema>
export type Delivery = z.infer<typeof deliveryPreferencesSchema>
export type Quiet = z.infer<typeof attentionSchema>
export type Alerts = z.infer<typeof notificationPreferencesSchema>
export type Channels = z.infer<typeof notificationChannelPreferencesSchema>

function syncLanguage(language: Appearance['language']) {
  writeStoredLocale(language)
  applyDocumentLocale(language)
}
function write(ctx: SettingsContext) {
  ctx.signal.throwIfAborted()
  if (!ctx.writable) throw new Error('denied')
}
async function rpc(ctx: SettingsContext, name: string, args?: Record<string, unknown>) {
  const result = await scopedRpc(ctx, name, args)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return result
}
export async function readAppearance(ctx: SettingsContext) {
  const result = await cachedRead(
    {
      userId: ctx.session.user.id,
      key: 'account-settings:appearance:' + (ctx.academy ? 'academy' : 'portal'),
      ttlMs: 30_000,
      signal: ctx.signal,
    },
    async (signal) => {
      const scopedCtx = { ...ctx, signal }
      if (ctx.academy)
        return academyPersonalSettingsSchema.parse(await rpc(scopedCtx, 'academy_personal_settings'))
      return {
        appearance: uiPreferencesSchema.parse(await rpc(scopedCtx, 'ui_preferences')),
        display_name: '',
      }
    },
  )
  syncLanguage(result.appearance.language)
  return result
}
export async function saveAppearance(ctx: SettingsContext, values: Appearance) {
  write(ctx)
  const patch = academyAppearanceSchema
    .pick({ theme: true, language: true })
    .parse({ theme: values.theme, language: values.language })
  const response = await rpc(ctx, ctx.academy ? 'academy_save_appearance' : 'save_ui_preferences', {
    p_patch: patch,
  })
  const saved = (ctx.academy ? academyAppearanceSchema : uiPreferencesSchema).parse(response)
  if (saved.theme !== patch.theme || saved.language !== patch.language) throw new Error('changed')
  syncLanguage(saved.language)
  invalidateQueryCache('account-settings:appearance:')
  return saved
}
export async function persistUiPreferencePatch(
  ctx: SettingsContext,
  patch: Pick<UiPreferencesPatch, 'theme' | 'language'>,
): Promise<Appearance | z.infer<typeof uiPreferencesSchema>>
export async function persistUiPreferencePatch(
  ctx: SettingsContext,
  patch: UiPreferencesPatch,
): Promise<Appearance | z.infer<typeof uiPreferencesSchema> | null>
export async function persistUiPreferencePatch(ctx: SettingsContext, patch: UiPreferencesPatch) {
  write(ctx)
  const effectivePatch: UiPreferencesPatch = ctx.academy
    ? {
        ...(patch.theme !== undefined ? { theme: patch.theme } : {}),
        ...(patch.language !== undefined ? { language: patch.language } : {}),
      }
    : patch
  if (ctx.academy && Object.keys(effectivePatch).length === 0) return null
  const name = ctx.academy ? 'academy_save_appearance' : 'save_ui_preferences'
  const response = await rpc(ctx, name, { p_patch: effectivePatch })
  const saved = (ctx.academy ? academyAppearanceSchema : uiPreferencesSchema).parse(response)
  if (effectivePatch.language !== undefined) syncLanguage(saved.language)
  invalidateQueryCache('account-settings:appearance:')
  return saved
}
export async function saveName(ctx: SettingsContext, value: string) {
  write(ctx)
  if (!ctx.academy) throw new Error('denied')
  const name = z.string().trim().min(1).max(120).parse(value)
  const saved = z.literal(name).parse(await rpc(ctx, 'academy_save_display_name', { p_display_name: name }))
  invalidateQueryCache('account-settings:appearance:')
  return saved
}
const preferences = {
  dashboard_preferences: dashboardPreferencesSchema,
  attention_preferences: attentionSchema,
  delivery_preferences: deliveryPreferencesSchema,
  notification_preferences: notificationPreferencesSchema,
  notification_channel_preferences: notificationChannelPreferencesSchema,
}
export function reorderLayout(value: DashboardPreferences) {
  const order = [...value.widget_order]
  const day = order.indexOf('teaching_day')
  const follow = order.indexOf('followups')
  if (day < 0 || follow < 0) throw new Error('layout')
  order[day] = 'followups'
  order[follow] = 'teaching_day'
  return { ...value, widget_order: order }
}
export async function authenticatorAvailable(ctx: SettingsContext) {
  if (!ctx.writable) return false
  if (
    !ctx.academy &&
    !(await readProfileRoles(ctx.client, ctx.session, ctx.signal)).some(
      (role) => role === 'admin' || role === 'owner',
    )
  )
    return false
  return cachedRead(
    {
      userId: ctx.session.user.id,
      key: 'account-settings:authenticator:' + (ctx.academy ? 'academy' : 'portal'),
      ttlMs: 30_000,
      signal: ctx.signal,
    },
    async (signal) => (await rpc({ ...ctx, signal }, 'authenticator_settings_available')) === true,
  )
}
type Preference = keyof typeof preferences
function preference<T extends Preference>(ctx: SettingsContext, key: T) {
  if (ctx.academy && key !== 'delivery_preferences') throw new Error('denied')
  return preferences[key]
}
export async function readPreference<T extends Preference>(ctx: SettingsContext, key: T) {
  const schema = preference(ctx, key)
  const cacheKey = 'account-settings:pref:' + (ctx.academy ? 'academy:' : 'portal:') + key
  return cachedRead(
    { userId: ctx.session.user.id, key: cacheKey, ttlMs: 30_000, signal: ctx.signal },
    async (signal) => schema.parse(await rpc({ ...ctx, signal }, key)) as z.infer<(typeof preferences)[T]>,
  )
}
export async function savePreference<T extends Preference>(
  ctx: SettingsContext,
  key: T,
  values: z.infer<(typeof preferences)[T]>,
) {
  write(ctx)
  const schema = preference(ctx, key)
  const { version, ...fields } = schema.parse(values)
  const p_payload = 'channels' in fields ? fields.channels : fields
  const saved = schema.parse(await rpc(ctx, 'save_' + key, { p_payload, p_expected_version: version }))
  if (saved.version <= version) throw new Error('changed')
  invalidateQueryCache('account-settings:pref:' + (ctx.academy ? 'academy:' : 'portal:') + key)
  return saved as z.infer<(typeof preferences)[T]>
}
const hours = z.literal([0, 8, 168, 336])
const policy = z.object({
  hours: hours.nullable(),
  default_hours: hours,
  version: z.int().nonnegative(),
  can_edit: z.boolean(),
})
export type Policy = z.infer<typeof policy>
export async function retention(ctx: SettingsContext, change?: { policy: Policy; hours: number }) {
  if (ctx.academy || !ctx.permissions.includes('users.manage')) return null
  const roles = await readProfileRoles(ctx.client, ctx.session, ctx.signal)
  if (!roles.some((role) => role === 'admin' || role === 'owner')) return null
  if (!change) return policy.parse(await rpc(ctx, 'chat_retention_policy', { p_room_id: null }))
  write(ctx)
  if (!change.policy.can_edit) throw new Error('denied')
  const saved = policy.parse(
    await rpc(ctx, 'set_chat_retention_policy', {
      p_room_id: null,
      p_hours: hours.parse(change.hours),
      p_expected_version: change.policy.version,
    }),
  )
  if (saved.version <= change.policy.version || saved.default_hours !== change.hours)
    throw new Error('changed')
  return saved
}
