import { it, expect, vi, beforeEach, afterEach } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { pushWorker, subscribe, revoke, readDevices } from '../app/lib/account-push'
import { browserSubscription, bindPushDevice, clearPushDevice } from '../shared/settings/push-browser'
vi.mock('../shared/settings/push-browser', () => ({
  pushSupported: () => true,
  pushCapability: () => 'ready',
  bindPushDevice: vi.fn(),
  clearPushDevice: vi.fn(),
  browserSubscription: vi.fn(),
  currentPushToken: vi.fn(async () => null),
}))
const id = '125678aa-d36c-4caa-a640-91f06a350426'
const key = 'A'.repeat(87)
const devices = { devices: [], enabled: true, public_key: key }
const account = { user: { id }, access_token: 'fixture' } as Session
function setup() {
  const results: Record<string, unknown> = {
    my_push_devices: devices,
    register_push_device: id,
    remove_push_device: true,
  }
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => ({ data: results[key] }),
  }))
  const client = {
    rpc,
    auth: { getSession: async () => ({ data: { session: account } }) },
  } as unknown as SupabaseClient
  const controller = new AbortController()
  const ctx = {
    session: account,
    client,
    permissions: [],
    academy: false,
    writable: true,
    signal: controller.signal,
  }
  return { rpc, ctx, controller, results }
}
const active = { scriptURL: 'https://example.invalid/sw.js' }
const service = { getRegistration: vi.fn(), register: vi.fn(), ready: Promise.resolve({ active }) }
beforeEach(() => {
  vi.clearAllMocks()
  vi.stubGlobal('navigator', { serviceWorker: service })
  service.getRegistration.mockResolvedValue({ active })
  vi.mocked(browserSubscription).mockResolvedValue({
    toJSON: () => ({
      endpoint: 'https://example.invalid',
      keys: { p256dh: 'p256dh-key', auth: 'auth-key' },
    }),
    unsubscribe: vi.fn(),
  } as unknown as PushSubscription)
})
afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})
it('ends setup when the service worker never activates', async () => {
  vi.useFakeTimers()
  vi.stubGlobal('navigator', { serviceWorker: { ...service, ready: new Promise(() => {}) } })
  service.getRegistration.mockResolvedValueOnce(undefined)
  const failed = expect(pushWorker()).rejects.toThrow('worker')
  await vi.advanceTimersByTimeAsync(15001)
  await failed
})
it('reads without prompting, then reuses the PWA for an explicit subscription', async () => {
  const { ctx, rpc } = setup()
  await readDevices(ctx)
  expect(browserSubscription).not.toHaveBeenCalled()
  await subscribe(ctx, devices, undefined, 'Testgerät')
  expect(service.register).not.toHaveBeenCalled()
  expect(rpc).toHaveBeenCalledWith('register_push_device', {
    p_label: 'Testgerät',
    p_device_token: expect.any(String),
    p_subscription: {
      endpoint: 'https://example.invalid',
      application_server_key: key,
      keys: { p256dh: 'p256dh-key', auth: 'auth-key' },
    },
  })
  expect(bindPushDevice).toHaveBeenCalledWith(id, expect.any(String))
})
it('installs only when no existing service worker owns the root', async () => {
  service.getRegistration.mockResolvedValueOnce(undefined)
  await pushWorker()
  expect(service.register).toHaveBeenCalledWith('/push-sw.js', { scope: '/' })
  service.getRegistration.mockResolvedValueOnce({
    active: { scriptURL: 'https://example.invalid/another.js' },
  })
  await expect(pushWorker()).rejects.toThrow('worker')
  expect(service.register).toHaveBeenCalledTimes(1)
})
it('never binds a new session or clears the wrong local device', async () => {
  const { ctx, controller } = setup()
  const device = { id, device_token: id, label: 'test', expires_at: '', created_at: '' }
  await revoke(ctx, device, undefined)
  expect(clearPushDevice).not.toHaveBeenCalled()
  controller.abort()
  await expect(subscribe(ctx, devices, undefined, '')).rejects.toThrow()
  expect(browserSubscription).not.toHaveBeenCalled()
  expect(bindPushDevice).not.toHaveBeenCalled()
})
