import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import vm from 'node:vm'
import { describe, expect, it, vi } from 'vitest'

const pushSwPath = resolve(process.cwd(), 'public/push-sw.js')
const swPath = resolve(process.cwd(), 'public/sw.js')
const pushSwSource = readFileSync(pushSwPath, 'utf8')
const swSource = readFileSync(swPath, 'utf8')

type SwListener = (event: Record<string, unknown>) => void

interface MockCache {
  entries: Map<string, Response>
  match: ReturnType<typeof vi.fn>
  put: ReturnType<typeof vi.fn>
}

interface MockCaches {
  stores: Map<string, MockCache>
  open: ReturnType<typeof vi.fn>
  keys: ReturnType<typeof vi.fn>
  delete: ReturnType<typeof vi.fn>
}

function createMockCache(): MockCache {
  const entries = new Map<string, Response>()
  const keyOf = (request: Request | string) => (typeof request === 'string' ? request : request.url)
  return {
    entries,
    match: vi.fn(async (request: Request | string) => entries.get(keyOf(request))),
    put: vi.fn(async (request: Request | string, response: Response) => {
      entries.set(keyOf(request), response)
    }),
  }
}

function createMockCaches(initial: string[] = []): MockCaches {
  const stores = new Map<string, MockCache>()
  for (const name of initial) stores.set(name, createMockCache())
  return {
    stores,
    open: vi.fn(async (name: string) => {
      let store = stores.get(name)
      if (!store) {
        store = createMockCache()
        stores.set(name, store)
      }
      return store
    }),
    keys: vi.fn(async () => [...stores.keys()]),
    delete: vi.fn(async (name: string) => stores.delete(name)),
  }
}

function loadServiceWorker(
  source: string,
  options: {
    origin?: string
    caches?: MockCaches
    fetchImpl?: ReturnType<typeof vi.fn>
    importScriptsImpl?: ReturnType<typeof vi.fn>
    subscribeImpl?: ReturnType<typeof vi.fn>
    matchAllImpl?: ReturnType<typeof vi.fn>
    skipWaitingImpl?: ReturnType<typeof vi.fn>
    claimImpl?: ReturnType<typeof vi.fn>
    portalPushTitle?: string
  } = {},
) {
  const listeners = new Map<string, SwListener[]>()
  const skipWaiting = options.skipWaitingImpl ?? vi.fn(async () => {})
  const claim = options.claimImpl ?? vi.fn(async () => {})
  const subscribe = options.subscribeImpl ?? vi.fn(async () => ({ endpoint: 'https://push.example/new' }))
  const matchAll = options.matchAllImpl ?? vi.fn(async () => [])
  const fetchMock = options.fetchImpl ?? vi.fn()
  const importScripts = options.importScriptsImpl ?? vi.fn()
  const caches = options.caches ?? createMockCaches()
  const origin = options.origin ?? 'https://portal.example'

  const selfObj = {
    location: new URL(origin),
    registration: {
      pushManager: { subscribe },
      showNotification: vi.fn(async () => {}),
    },
    clients: {
      claim,
      matchAll,
      openWindow: vi.fn(async () => {}),
    },
    skipWaiting,
    addEventListener(type: string, handler: SwListener) {
      const list = listeners.get(type) ?? []
      list.push(handler)
      listeners.set(type, list)
    },
  }

  const context = vm.createContext({
    self: selfObj,
    caches,
    fetch: fetchMock,
    importScripts,
    URL,
    Promise,
    Headers,
    Response,
    Request,
    ...(options.portalPushTitle !== undefined ? { PORTAL_PUSH_TITLE: options.portalPushTitle } : {}),
  })

  vm.runInContext(source, context, { filename: 'sw-under-test.js' })

  const dispatch = async (type: string, event: Record<string, unknown> = {}) => {
    const pending: Promise<unknown>[] = []
    let responsePromise: Promise<Response> | undefined
    const enriched = {
      ...event,
      waitUntil(promise: Promise<unknown>) {
        pending.push(promise)
      },
      respondWith(promise: Promise<Response>) {
        responsePromise = promise
      },
    }
    for (const handler of listeners.get(type) ?? []) {
      handler(enriched)
    }
    await Promise.all(pending)
    return {
      handled: responsePromise !== undefined,
      responsePromise,
    }
  }

  return {
    listeners,
    dispatch,
    skipWaiting,
    claim,
    subscribe,
    matchAll,
    fetchMock,
    importScripts,
    caches,
  }
}

function makeBasicResponse(body: string, contentType: string, status = 200, extraHeaders?: HeadersInit) {
  const headers = new Headers(extraHeaders)
  headers.set('content-type', contentType)
  return {
    ok: status >= 200 && status < 300,
    status,
    type: 'basic',
    headers,
    body,
    clone() {
      return makeBasicResponse(body, contentType, status, headers)
    },
  } as unknown as Response
}

function makeRequest(url: string, init: { method?: string; mode?: string; headers?: HeadersInit } = {}) {
  return {
    url,
    method: init.method ?? 'GET',
    mode: init.mode ?? 'cors',
    headers: new Headers(init.headers),
  }
}

describe('push-sw.js contracts', () => {
  it('preserves required Rust-verified identifiers and generic push behavior', () => {
    expect(pushSwSource).toContain('/notifications')
    expect(pushSwSource).toContain('/icons/icon-192.png')
    expect(pushSwSource).toContain('PORTAL_PUSH_TITLE')
    expect(pushSwSource).toContain('binding()')
    expect(pushSwSource).toContain('/^[0-9a-f-]{36}$/')
    expect(pushSwSource).toContain("['de', 'en']")
    expect(pushSwSource).not.toContain('Authorization')
    expect(pushSwSource).not.toContain('access_token')
  })

  it('re-subscribes safely on pushsubscriptionchange and broadcasts without tokens', async () => {
    const clientA = { postMessage: vi.fn() }
    const clientB = { postMessage: vi.fn() }
    const matchAll = vi.fn(async () => [clientA, clientB])
    const subscribe = vi.fn(async () => ({ endpoint: 'https://push.example/renewed' }))
    const sw = loadServiceWorker(pushSwSource, { matchAllImpl: matchAll, subscribeImpl: subscribe })
    const options = { userVisibleOnly: true, applicationServerKey: new Uint8Array([1, 2, 3]) }

    await sw.dispatch('pushsubscriptionchange', { oldSubscription: { options } })

    expect(subscribe).toHaveBeenCalledTimes(1)
    expect(subscribe).toHaveBeenCalledWith(options)
    expect(matchAll).toHaveBeenCalledWith({ type: 'window', includeUncontrolled: false })
    expect(clientA.postMessage).toHaveBeenCalledWith({ type: 'luminovia-push-subscription-changed' })
    expect(clientB.postMessage).toHaveBeenCalledWith({ type: 'luminovia-push-subscription-changed' })
  })

  it('still broadcasts when renewal fails or oldSubscription.options is missing', async () => {
    const client = { postMessage: vi.fn() }
    const matchAll = vi.fn(async () => [client])
    const subscribe = vi.fn(async () => {
      throw new Error('permission revoked')
    })
    const sw = loadServiceWorker(pushSwSource, { matchAllImpl: matchAll, subscribeImpl: subscribe })

    await sw.dispatch('pushsubscriptionchange', {
      oldSubscription: { options: { userVisibleOnly: true } },
    })
    expect(subscribe).toHaveBeenCalledTimes(1)
    expect(client.postMessage).toHaveBeenCalledTimes(1)

    await sw.dispatch('pushsubscriptionchange', {})
    expect(subscribe).toHaveBeenCalledTimes(1)
    expect(client.postMessage).toHaveBeenCalledTimes(2)
  })

  it('does not re-subscribe when newSubscription is already supplied', async () => {
    const client = { postMessage: vi.fn() }
    const subscribe = vi.fn(async () => ({}))
    const sw = loadServiceWorker(pushSwSource, {
      matchAllImpl: vi.fn(async () => [client]),
      subscribeImpl: subscribe,
    })

    await sw.dispatch('pushsubscriptionchange', {
      oldSubscription: { options: { userVisibleOnly: true } },
      newSubscription: { endpoint: 'https://push.example/already-rotated' },
    })

    expect(subscribe).not.toHaveBeenCalled()
    expect(client.postMessage).toHaveBeenCalledWith({ type: 'luminovia-push-subscription-changed' })
  })
})

describe('sw.js contracts and runtime behavior', () => {
  it('satisfies edition preflight and academy_registry invariants', () => {
    const withoutComments = swSource
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line.length > 0 && !line.startsWith('//'))
    expect(withoutComments[0]).toBe("importScripts('/push-sw.js')")
    expect(swSource).toContain('push-sw.js')
    expect(swSource).not.toContain('luminovia-logo')
    expect(swSource).not.toContain('workbox-')
    const quotedSegments = swSource.split(/["']/)
    for (const segment of quotedSegments) {
      const normalized = segment.startsWith('/') ? segment.slice(1) : segment
      expect(normalized).not.toBe('manifest.webmanifest')
      expect(normalized).not.toBe('icons/apple-touch-icon.png')
    }
  })

  it('imports push-sw.js, skips waiting on install, purges stale caches on activate, and clears on message', async () => {
    const caches = createMockCaches(['luminovia-shell-v1', 'legacy-cache', 'workbox-precache-v2'])
    const sw = loadServiceWorker(swSource, { caches })

    expect(sw.importScripts).toHaveBeenCalledWith('/push-sw.js')

    await sw.dispatch('install')
    expect(sw.skipWaiting).toHaveBeenCalledTimes(1)

    await sw.dispatch('activate')
    expect(caches.delete).toHaveBeenCalledWith('legacy-cache')
    expect(caches.delete).toHaveBeenCalledWith('workbox-precache-v2')
    expect(caches.delete).not.toHaveBeenCalledWith('luminovia-shell-v1')
    expect(caches.stores.has('luminovia-shell-v1')).toBe(true)
    expect(sw.claim).toHaveBeenCalledTimes(1)

    await sw.dispatch('message', { data: { type: 'luminovia-clear-shell-cache' } })
    expect(caches.delete).toHaveBeenCalledWith('luminovia-shell-v1')
    expect(caches.stores.has('luminovia-shell-v1')).toBe(false)
  })

  it('caches immutable /assets/* and /_nuxt/* GET requests cache-first', async () => {
    const caches = createMockCaches()
    const fetchMock = vi.fn(async () => makeBasicResponse('console.log(1)', 'application/javascript'))
    const sw = loadServiceWorker(swSource, { caches, fetchImpl: fetchMock })

    const assetReq = makeRequest('https://portal.example/assets/entry.123.js')
    const first = await sw.dispatch('fetch', { request: assetReq })
    expect(first.handled).toBe(true)
    expect((await first.responsePromise)?.status).toBe(200)
    expect(fetchMock).toHaveBeenCalledTimes(1)

    const second = await sw.dispatch('fetch', { request: assetReq })
    expect(second.handled).toBe(true)
    expect((await second.responsePromise)?.status).toBe(200)
    expect(fetchMock).toHaveBeenCalledTimes(1)

    const nuxtReq = makeRequest('https://portal.example/_nuxt/chunk.456.js')
    const third = await sw.dispatch('fetch', { request: nuxtReq })
    expect(third.handled).toBe(true)
    expect(await third.responsePromise).toBeDefined()
    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(caches.stores.get('luminovia-shell-v1')?.entries.size).toBe(2)
  })

  it('bypasses API, auth, backend, manifest, runtime-config, worker, cross-origin, auth-header, and range requests', async () => {
    const sw = loadServiceWorker(swSource)
    const bypassed = [
      makeRequest('https://portal.example/rest/v1/courses'),
      makeRequest('https://portal.example/functions/v1/mail'),
      makeRequest('https://portal.example/auth/v1/user'),
      makeRequest('https://portal.example/auth/callback', { mode: 'navigate' }),
      makeRequest('https://portal.example/api/openapi.json'),
      makeRequest('https://portal.example/backend/health'),
      makeRequest('https://portal.example/storage/v1/object/file'),
      makeRequest('https://portal.example/realtime/v1/ws'),
      makeRequest('https://portal.example/manifest.webmanifest'),
      makeRequest('https://portal.example/icons/apple-touch-icon.png'),
      makeRequest('https://portal.example/sw.js'),
      makeRequest('https://portal.example/push-sw.js'),
      makeRequest('https://portal.example/runtime-config.js'),
      makeRequest('https://portal.example/assets/secret.js', {
        headers: { Authorization: 'Bearer token' },
      }),
      makeRequest('https://portal.example/assets/video.mp4', {
        headers: { Range: 'bytes=0-10' },
      }),
      makeRequest('https://portal.example/assets/entry.js', { method: 'POST' }),
      makeRequest('https://other.example/assets/entry.js'),
    ]

    for (const request of bypassed) {
      const result = await sw.dispatch('fetch', { request })
      expect(result.handled).toBe(false)
    }
    expect(sw.fetchMock).not.toHaveBeenCalled()
    expect(sw.caches.open).not.toHaveBeenCalled()
  })

  it('uses network-first with /index.html fallback for SPA navigations', async () => {
    const caches = createMockCaches()
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(makeBasicResponse('<!doctype html><title>Portal</title>', 'text/html'))
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
    const sw = loadServiceWorker(swSource, { caches, fetchImpl: fetchMock })

    const nav = makeRequest('https://portal.example/courses/42', { mode: 'navigate' })
    const online = await sw.dispatch('fetch', { request: nav })
    expect(online.handled).toBe(true)
    expect((await online.responsePromise)?.status).toBe(200)
    expect(caches.stores.get('luminovia-shell-v1')?.entries.has('/index.html')).toBe(true)

    const offline = await sw.dispatch('fetch', { request: nav })
    expect(offline.handled).toBe(true)
    const fallback = (await offline.responsePromise) as unknown as { body: string }
    expect(fallback.body).toContain('Portal')
  })

  it('does not cache non-basic or no-store asset responses', async () => {
    const caches = createMockCaches()
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce({
        ok: true,
        status: 200,
        type: 'opaque',
        headers: new Headers(),
        clone() {
          return this
        },
      })
      .mockResolvedValueOnce(
        makeBasicResponse('volatile', 'application/javascript', 200, { 'cache-control': 'no-store' }),
      )
    const sw = loadServiceWorker(swSource, { caches, fetchImpl: fetchMock })

    const opaque = await sw.dispatch('fetch', {
      request: makeRequest('https://portal.example/assets/a.js'),
    })
    await opaque.responsePromise
    const noStore = await sw.dispatch('fetch', {
      request: makeRequest('https://portal.example/assets/b.js'),
    })
    await noStore.responsePromise

    expect(caches.stores.get('luminovia-shell-v1')?.entries.size ?? 0).toBe(0)
  })
})

describe('pwa.client.ts plugin', () => {
  it('relays push subscription changes via window event and posts cache-clear message on clearPortalQueries', async () => {
    const swEvents = new EventTarget()
    const winEvents = new EventTarget()
    const postMessage = vi.fn()
    const register = vi.fn(async () => ({}))
    const mockNavigator = {
      serviceWorker: {
        controller: { postMessage },
        register,
        addEventListener: swEvents.addEventListener.bind(swEvents),
        removeEventListener: swEvents.removeEventListener.bind(swEvents),
      },
    }
    const mockWindow = Object.assign(winEvents, {
      location: new URL('https://portal.example/'),
    })
    vi.stubGlobal('navigator', mockNavigator)
    vi.stubGlobal('window', mockWindow)
    vi.doMock('#app', () => ({ defineNuxtPlugin: (fn: () => void) => fn }))

    try {
      const { clearPortalQueries } = await import('../app/lib/query-client')
      vi.stubGlobal('document', { readyState: 'complete' })
      const { default: pwaPlugin } = await import('../app/plugins/pwa.client')
      ;(pwaPlugin as unknown as () => void)()

      let relayedCount = 0
      winEvents.addEventListener('luminovia:push-subscription-changed', () => {
        relayedCount++
      })

      swEvents.dispatchEvent(new MessageEvent('message', { data: { type: 'unrelated' } }))
      expect(relayedCount).toBe(0)

      swEvents.dispatchEvent(
        new MessageEvent('message', { data: { type: 'luminovia-push-subscription-changed' } }),
      )
      expect(relayedCount).toBe(1)

      clearPortalQueries()
      expect(postMessage).toHaveBeenCalledWith({ type: 'luminovia-clear-shell-cache' })
      expect(register).not.toHaveBeenCalled()
    } finally {
      vi.doUnmock('#app')
      vi.unstubAllGlobals()
    }
  })
})
