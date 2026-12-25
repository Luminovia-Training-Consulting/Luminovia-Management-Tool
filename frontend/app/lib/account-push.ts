import { z } from 'zod'
import type { SettingsContext } from './account-settings'
import { assertCurrent } from './portal-setup'
import { scopedRpc } from './scoped-rpc'
import { pushDevicesSchema } from '../../shared/settings/schema'
import {
  bindPushDevice,
  browserSubscription,
  clearPushDevice,
  currentPushToken,
  pushSupported,
  pushCapability,
} from '../../shared/settings/push-browser'
import { safeRandomUuid } from './random-uuid'

export { pushCapability }
export type PushDevices = z.infer<typeof pushDevicesSchema>
export type Device = PushDevices['devices'][number]
async function check(ctx: SettingsContext) {
  if (ctx.academy || !ctx.writable) throw new Error('denied')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
}
export async function readDevices(ctx: SettingsContext) {
  await check(ctx)
  const data = pushDevicesSchema.parse(await scopedRpc(ctx, 'my_push_devices'))
  let token: string | null = null
  if (pushSupported()) {
    try {
      token = await currentPushToken(ctx.session.user.id)
    } catch {
      // Degraded or private browsers may reject IndexedDB access; still render server device state.
      token = null
    }
  }
  await check(ctx)
  return { data, current: data.devices.find((device) => device.device_token === token) }
}
export async function pushWorker() {
  const service = navigator.serviceWorker
  const existing = await service.getRegistration()
  // A running portal PWA owns the root scope. Never replace or force-activate it.
  if (!existing) await service.register('/push-sw.js', { scope: '/' })
  let timer: ReturnType<typeof setTimeout> | undefined
  try {
    const registration = existing?.active
      ? existing
      : await Promise.race([
          service.ready,
          new Promise<never>((_, reject) => {
            timer = setTimeout(() => reject(new Error('worker')), 15000)
          }),
        ])
    const worker = registration.active
    if (!worker || !['/sw.js', '/push-sw.js'].includes(new URL(worker.scriptURL).pathname))
      throw new Error('worker')
  } finally {
    clearTimeout(timer)
  }
}
export async function subscribe(
  ctx: SettingsContext,
  devices: PushDevices,
  current: Device | undefined,
  label: string,
) {
  const key = devices.public_key
  const name = z.string().trim().max(80).parse(label) || current?.label || 'Dieses Gerät'
  if (!key || !devices.enabled || pushCapability() !== 'ready') throw new Error('unavailable')
  await check(ctx)
  await pushWorker()
  await check(ctx)
  const subscription = await browserSubscription(key)
  const payload = z
    .object({
      endpoint: z.string().min(1),
      keys: z.object({ p256dh: z.string().min(1), auth: z.string().min(1) }),
    })
    .parse(subscription.toJSON())
  const token = current?.device_token ?? safeRandomUuid()
  try {
    await check(ctx)
    const id = await scopedRpc(ctx, 'register_push_device', {
      p_subscription: {
        endpoint: payload.endpoint,
        application_server_key: key,
        keys: payload.keys,
      },
      p_device_token: token,
      p_label: name,
    })
    z.uuid().parse(id)
    await check(ctx)
    await bindPushDevice(ctx.session.user.id, token)
  } catch (error) {
    if (!current && !ctx.signal.aborted) await subscription.unsubscribe()
    throw error
  }
}
export async function revoke(ctx: SettingsContext, device: Device, current: Device | undefined) {
  await check(ctx)
  const id = z.uuid().parse(device.id)
  if ((await scopedRpc(ctx, 'remove_push_device', { p_device_id: id })) !== true) throw new Error('changed')
  if (id === current?.id) {
    await check(ctx)
    try {
      await clearPushDevice(ctx.session.user.id)
    } catch {
      throw new Error('cleanup')
    }
  }
}
