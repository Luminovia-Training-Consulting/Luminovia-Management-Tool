// Opt-in teaching-only offline schedule snapshot stored in IndexedDB.
// Never auto-saves, strictly actor-scoped, expires after <= 7 days, and wipes on cache clear.
import { addDays } from 'date-fns'
import { z } from 'zod'
import { calendarExportSchema } from '../../shared/calendar/schema'
import { validZone } from '../../shared/courses/dates'
import { registerPortalCacheClearHook } from './query-client'
import { safeRandomUuid } from './random-uuid'
import { scopedRpc, type RequestContext } from './scoped-rpc'

export const OFFLINE_SCHEDULE_DB = 'luminovia-offline-schedule'
export const OFFLINE_SCHEDULE_VERSION = 2
export const OFFLINE_SCHEDULE_STORE = 'snapshot'
export const OFFLINE_SCHEDULE_MAX_DAYS = 7
export const OFFLINE_SCHEDULE_WINDOW_DAYS = 30
const MAX_TTL_MS = OFFLINE_SCHEDULE_MAX_DAYS * 86_400_000
const MAX_CLOCK_SKEW_MS = 60_000

const eventSchema = z.strictObject({
  title: z.string().max(200),
  starts_at: z.iso.datetime({ offset: true }),
  ends_at: z.iso.datetime({ offset: true }),
  time_zone: z.string().refine(validZone),
})

export const offlineScheduleSchema = z.strictObject({
  actor: z.uuid(),
  saved_at: z.iso.datetime({ offset: true }),
  expires_at: z.iso.datetime({ offset: true }),
  items: z.array(eventSchema).max(500),
})

export type OfflineScheduleEvent = z.infer<typeof eventSchema>
export type OfflineScheduleSnapshot = z.infer<typeof offlineScheduleSchema>

let activeActor: string | null | undefined
let generation = 0
let revision = 0
let serial: Promise<unknown> = Promise.resolve()
let channel: BroadcastChannel | null = null
const listeners = new Set<() => void>()
const requests = new Set<AbortController>()
const transactions = new Set<IDBTransaction>()

function notify() {
  revision++
  for (const listener of listeners) listener()
}

function getChannel(): BroadcastChannel | null {
  if (!channel && typeof BroadcastChannel !== 'undefined') {
    try {
      channel = new BroadcastChannel(OFFLINE_SCHEDULE_DB)
      channel.onmessage = (event: MessageEvent<unknown>) => {
        if (event.data === 'changed' || event.data === 'clear') notify()
      }
    } catch {
      return null
    }
  }
  return channel
}

function announceCommittedChange() {
  notify()
  try {
    getChannel()?.postMessage('changed')
  } catch {
    // Epoch guard keeps writes fenced when cross-tab messaging is unavailable.
  }
}

function cancelPendingWork() {
  generation++
  for (const controller of requests) controller.abort()
  requests.clear()
  for (const tx of transactions) {
    try {
      tx.abort()
    } catch {
      // Completed transactions can no longer be aborted.
    }
  }
  transactions.clear()
  notify()
}

function enqueue<T>(operation: () => Promise<T>): Promise<T> {
  const result = serial.then(operation, operation)
  serial = result.then(
    () => undefined,
    () => undefined,
  )
  return result
}

const cancelledError = () => new DOMException('Offline storage cancelled', 'AbortError')

export function isOfflineStorageAvailable(): boolean {
  try {
    return typeof indexedDB !== 'undefined' && indexedDB !== null && typeof indexedDB.open === 'function'
  } catch {
    return false
  }
}

export function isSnapshotValid(snapshot: OfflineScheduleSnapshot, actor: string, now = Date.now()): boolean {
  if (snapshot.actor !== actor) return false
  const savedMs = Date.parse(snapshot.saved_at)
  const expiresMs = Date.parse(snapshot.expires_at)
  if (!Number.isFinite(savedMs) || !Number.isFinite(expiresMs)) return false
  return (
    expiresMs > now &&
    savedMs <= now + MAX_CLOCK_SKEW_MS &&
    expiresMs > savedMs &&
    expiresMs - savedMs <= MAX_TTL_MS
  )
}

export function subscribeOfflineSchedule(listener: () => void): () => void {
  if (typeof window !== 'undefined' && !listeners.size) {
    window.addEventListener('focus', notify)
  }
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
    if (typeof window !== 'undefined' && !listeners.size) {
      window.removeEventListener('focus', notify)
    }
  }
}

export function offlineScheduleRevision(): number {
  return revision
}

function withStore<T>(
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore, setResult: (value: T) => void) => void,
  isValid?: () => boolean,
): Promise<T> {
  if (!isOfflineStorageAvailable()) return Promise.reject(new Error('offline_storage_unavailable'))
  return new Promise<T>((resolve, reject) => {
    let request: IDBOpenDBRequest
    try {
      request = indexedDB.open(OFFLINE_SCHEDULE_DB, OFFLINE_SCHEDULE_VERSION)
    } catch {
      reject(new Error('offline_storage_unavailable'))
      return
    }
    let blocked = false
    request.onupgradeneeded = () => {
      if (!request.result.objectStoreNames.contains(OFFLINE_SCHEDULE_STORE)) {
        request.result.createObjectStore(OFFLINE_SCHEDULE_STORE)
      }
    }
    request.onblocked = () => {
      blocked = true
      reject(new Error('offline_storage_unavailable'))
    }
    request.onerror = () => reject(new Error('offline_storage_unavailable'))
    request.onsuccess = () => {
      const db = request.result
      db.onversionchange = () => db.close()
      if (blocked || (isValid && !isValid())) {
        db.close()
        reject(cancelledError())
        return
      }
      let tx: IDBTransaction
      try {
        tx = db.transaction(OFFLINE_SCHEDULE_STORE, mode)
      } catch {
        db.close()
        reject(new Error('offline_storage_unavailable'))
        return
      }
      transactions.add(tx)
      let output: T
      tx.oncomplete = () => {
        transactions.delete(tx)
        db.close()
        resolve(output)
      }
      tx.onabort = tx.onerror = () => {
        transactions.delete(tx)
        db.close()
        reject(cancelledError())
      }
      run(tx.objectStore(OFFLINE_SCHEDULE_STORE), (value) => {
        output = value
      })
    }
  })
}

async function readEpoch(isValid: () => boolean): Promise<string | undefined> {
  return withStore<string | undefined>(
    'readonly',
    (store, setResult) => {
      const req = store.get('epoch')
      req.onsuccess = () => setResult(typeof req.result === 'string' ? req.result : undefined)
    },
    isValid,
  )
}

async function writeSnapshot(
  snapshot: OfflineScheduleSnapshot,
  epoch: string | undefined,
  isValid: () => boolean,
): Promise<boolean> {
  return withStore<boolean>(
    'readwrite',
    (store, setResult) => {
      const req = store.get('epoch')
      req.onsuccess = () => {
        const currentEpoch = typeof req.result === 'string' ? req.result : undefined
        const ok = currentEpoch === epoch && isValid()
        if (ok) store.put(snapshot, 'current')
        setResult(ok)
      }
    },
    isValid,
  )
}

async function deleteSnapshot(expectedActor?: string): Promise<boolean> {
  if (!isOfflineStorageAvailable()) return false
  return withStore<boolean>('readwrite', (store, setResult) => {
    const req = store.get('current')
    req.onsuccess = () => {
      const parsed = offlineScheduleSchema.safeParse(req.result)
      const shouldDelete = !expectedActor || !parsed.success || parsed.data.actor === expectedActor
      if (shouldDelete) {
        store.delete('current')
        store.put(safeRandomUuid(), 'epoch')
      }
      setResult(shouldDelete)
    }
  })
}

/** Wipe the snapshot when switching away from an actor or signing out. */
export async function synchronizeOfflineScheduleActor(actor: string | null): Promise<void> {
  if (activeActor === actor) return
  const previous = activeActor
  activeActor = actor
  cancelPendingWork()
  if (!isOfflineStorageAvailable()) return
  getChannel()
  if (previous) {
    await enqueue(() => deleteSnapshot(previous)).catch(() => false)
  }
}

/** Read only the current actor's unexpired teaching snapshot; discard expired or corrupt rows. */
export async function readOfflineSchedule(
  actor: string,
  now = Date.now(),
): Promise<OfflineScheduleSnapshot | null> {
  if (!isOfflineStorageAvailable()) return null
  if (activeActor !== undefined && activeActor !== actor) return null
  const stamp = generation
  const isValid = () => (activeActor === undefined || activeActor === actor) && generation === stamp
  try {
    const result = await enqueue(() =>
      withStore<OfflineScheduleSnapshot | null>(
        'readwrite',
        (store, setResult) => {
          const req = store.get('current')
          req.onsuccess = () => {
            if (req.result === undefined) {
              setResult(null)
              return
            }
            const parsed = offlineScheduleSchema.safeParse(req.result)
            if (!parsed.success) {
              store.delete('current')
              setResult(null)
              return
            }
            if (parsed.data.actor !== actor) {
              setResult(null)
              return
            }
            if (!isSnapshotValid(parsed.data, actor, now)) {
              store.delete('current')
              setResult(null)
              return
            }
            setResult(parsed.data)
          }
        },
        isValid,
      ),
    )
    return isValid() ? result : null
  } catch {
    return null
  }
}

/** Clear the stored snapshot and bump the epoch to fence any in-flight save. */
export async function clearOfflineSchedule(): Promise<void> {
  cancelPendingWork()
  if (!isOfflineStorageAvailable()) return
  const removed = await enqueue(() => deleteSnapshot()).catch(() => false)
  if (removed) announceCommittedChange()
}

/** Explicitly opt-in while online to persist only confirmed teaching sessions for the next 30 days. */
export async function refreshOfflineSchedule(
  ctx: RequestContext,
  now = Date.now(),
): Promise<OfflineScheduleSnapshot> {
  if (typeof navigator !== 'undefined' && navigator.onLine === false) {
    throw new Error('offline')
  }
  if (!isOfflineStorageAvailable()) {
    throw new Error('offline_storage_unavailable')
  }
  const actor = ctx.session.user.id
  if (activeActor !== undefined && activeActor !== actor) {
    throw new Error('offline_actor_changed')
  }
  activeActor = actor
  const stamp = generation
  const controller = new AbortController()
  const onParentAbort = () => controller.abort(ctx.signal.reason)
  if (ctx.signal.aborted) {
    controller.abort(ctx.signal.reason)
    throw cancelledError()
  }
  ctx.signal.addEventListener('abort', onParentAbort, { once: true })
  const isValid = () => !controller.signal.aborted && activeActor === actor && generation === stamp
  requests.add(controller)
  try {
    const epoch = await enqueue(() => readEpoch(isValid))
    const current = new Date(now)
    const utcStart = new Date(Date.UTC(current.getUTCFullYear(), current.getUTCMonth(), current.getUTCDate()))
    const utcUntil = addDays(utcStart, OFFLINE_SCHEDULE_WINDOW_DAYS)
    const raw = await scopedRpc({ ...ctx, signal: controller.signal }, 'export_my_calendar', {
      p_from: utcStart.toISOString(),
      p_until: utcUntil.toISOString(),
      p_include_private: false,
    })
    if (!isValid()) throw cancelledError()
    const events = calendarExportSchema.parse(raw)
    if (events.some((event) => event.kind !== 'assignment')) {
      throw new Error('offline_private_event_rejected')
    }
    const savedAt = Date.now()
    const snapshot = offlineScheduleSchema.parse({
      actor,
      saved_at: new Date(savedAt).toISOString(),
      expires_at: new Date(savedAt + MAX_TTL_MS).toISOString(),
      items: events.map((event) => ({
        title: event.title,
        starts_at: event.starts_at,
        ends_at: event.ends_at,
        time_zone: event.time_zone,
      })),
    })
    const committed = await enqueue(() => writeSnapshot(snapshot, epoch, isValid))
    if (!committed || !isValid()) throw cancelledError()
    announceCommittedChange()
    return snapshot
  } finally {
    ctx.signal.removeEventListener('abort', onParentAbort)
    requests.delete(controller)
  }
}

/** Test-only helper to reset in-memory actor scoping without bypassing cache-clear wipes. */
export function resetOfflineScheduleMemoryState(): void {
  activeActor = undefined
  cancelPendingWork()
}

registerPortalCacheClearHook(() => {
  activeActor = null
  void clearOfflineSchedule().catch(() => undefined)
})
