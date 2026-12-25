/* global PORTAL_PUSH_TITLE */
// Notification data is deliberately generic. No API response/private file cache.
const bindingDatabase = 'luminovia-push-binding'
const notificationTitle = typeof PORTAL_PUSH_TITLE === 'string' ? PORTAL_PUSH_TITLE : 'Luminovia'

function binding() {
  return new Promise((resolve) => {
    const open = indexedDB.open(bindingDatabase, 1)
    open.onupgradeneeded = () => open.result.createObjectStore('binding')
    open.onerror = () => resolve(null)
    open.onsuccess = () => {
      const db = open.result
      const request = db.transaction('binding').objectStore('binding').get('current')
      request.onsuccess = () => {
        resolve(request.result ?? null)
        db.close()
      }
      request.onerror = () => {
        resolve(null)
        db.close()
      }
    }
  })
}

self.addEventListener('push', (event) => {
  event.waitUntil(
    (async () => {
      let payload
      try {
        payload = event.data?.json()
      } catch {
        return
      }
      const current = await binding()
      if (
        !current ||
        !payload ||
        payload.token !== current.token ||
        !/^[0-9a-f-]{36}$/.test(payload.id ?? '') ||
        !['de', 'en'].includes(payload.locale)
      )
        return
      const german = payload.locale === 'de'
      await self.registration.showNotification(notificationTitle, {
        body: german ? 'Es gibt eine neue Meldung im Portal.' : 'There is a new update in the portal.',
        icon: '/icons/icon-192.png',
        badge: '/icons/icon-192.png',
        tag: `luminovia-${payload.id}`,
        data: { path: '/notifications' },
      })
    })(),
  )
})
self.addEventListener('notificationclick', (event) => {
  event.notification.close()
  // No push-controlled URL, token, signed link or account identifier is opened.
  event.waitUntil(
    (async () => {
      const destination = new URL('/notifications', self.location.origin).href
      const windows = await self.clients.matchAll({
        type: 'window',
        includeUncontrolled: true,
      })
      // Reuse an inbox tab without replacing open forms or other unsaved work.
      const existing = windows.find((client) => client.url === destination)
      if (existing) await existing.focus()
      else await self.clients.openWindow(destination)
    })(),
  )
})
self.addEventListener('pushsubscriptionchange', (event) => {
  // Never store auth tokens in the service worker or IndexedDB; let open tabs re-register.
  event.waitUntil(
    (async () => {
      if (!event.newSubscription && event.oldSubscription?.options) {
        try {
          await self.registration.pushManager.subscribe(event.oldSubscription.options)
        } catch {
          // Renewal may fail when permission was revoked or options expired.
        }
      }
      const windows = await self.clients.matchAll({
        type: 'window',
        includeUncontrolled: false,
      })
      for (const client of windows) {
        client.postMessage({ type: 'luminovia-push-subscription-changed' })
      }
    })(),
  )
})
