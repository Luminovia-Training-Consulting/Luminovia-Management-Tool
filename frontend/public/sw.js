// Portal shell Service Worker: keep Web Push working via /push-sw.js, cache only
// immutable hashed build assets and the SPA navigation shell fallback, and bypass
// all API, auth, runtime-config, and runtime-managed branding requests.
importScripts('/push-sw.js')

const CACHE_NAME = 'luminovia-shell-v1'
const IMMUTABLE_PREFIXES = ['/assets/', '/_nuxt/']
const EXCLUDED_PREFIXES = ['/backend/', '/rest/', '/functions/', '/auth/', '/storage/', '/realtime/', '/api/']

function isExcludedPath(pathname) {
  if (pathname === '/sw.js' || pathname === '/push-sw.js' || pathname.startsWith('/runtime-config')) {
    return true
  }
  return EXCLUDED_PREFIXES.some((prefix) => pathname === prefix.slice(0, -1) || pathname.startsWith(prefix))
}

function isImmutableAsset(pathname) {
  return IMMUTABLE_PREFIXES.some((prefix) => pathname.startsWith(prefix))
}

async function handleImmutableAsset(request) {
  const cache = await caches.open(CACHE_NAME)
  const cached = await cache.match(request)
  if (cached) return cached
  const response = await fetch(request)
  const cacheControl = (response.headers?.get('cache-control') ?? '').toLowerCase()
  if (response.ok && response.type === 'basic' && !cacheControl.includes('no-store')) {
    try {
      await cache.put(request, response.clone())
    } catch {
      // Storage quota or private browsing errors must not break asset loading.
    }
  }
  return response
}

async function handleNavigation(request) {
  try {
    const response = await fetch(request)
    const contentType = (response.headers?.get('content-type') ?? '').toLowerCase()
    if (response.ok && response.type === 'basic' && contentType.includes('text/html')) {
      try {
        const cache = await caches.open(CACHE_NAME)
        await cache.put('/index.html', response.clone())
      } catch {
        // Storage quota or private browsing errors must not block navigation.
      }
    }
    return response
  } catch (error) {
    const cache = await caches.open(CACHE_NAME)
    const fallback = await cache.match('/index.html')
    if (fallback) return fallback
    throw error
  }
}

self.addEventListener('install', () => {
  self.skipWaiting()
})

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      if (typeof caches !== 'undefined') {
        const keys = await caches.keys()
        await Promise.all(keys.filter((key) => key !== CACHE_NAME).map((key) => caches.delete(key)))
      }
      await self.clients.claim()
    })(),
  )
})

self.addEventListener('message', (event) => {
  if (event.data?.type !== 'luminovia-clear-shell-cache') return
  if (typeof caches === 'undefined') return
  const purge = caches.delete(CACHE_NAME)
  if (typeof event.waitUntil === 'function') {
    event.waitUntil(purge)
  }
})

self.addEventListener('fetch', (event) => {
  const { request } = event
  if (typeof caches === 'undefined' || request.method !== 'GET') return
  if (request.headers?.has('authorization') || request.headers?.has('range')) return
  let url
  try {
    url = new URL(request.url)
  } catch {
    return
  }
  if (url.origin !== self.location.origin) return
  if (isExcludedPath(url.pathname)) return
  if (request.mode === 'navigate') {
    event.respondWith(handleNavigation(request))
    return
  }
  if (isImmutableAsset(url.pathname)) {
    event.respondWith(handleImmutableAsset(request))
  }
})
