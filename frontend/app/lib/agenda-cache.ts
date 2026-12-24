import type { Appointment } from './agenda'
import { monthDays } from './agenda-display'
import { agendaRange } from './agenda-tools'
import { onClearQueryCache, onInvalidateDomainCache, SWR_STALE_WINDOW_MS } from './query-cache'
import { accessDenied } from './scoped-rpc'
import { readStorageJson, removeStorage, writeStorageJson } from './storage'

export type AgendaScope = 'personal' | 'courses'
export type AgendaSourceName = 'personal' | 'assignments' | 'courses' | 'events'
export type AgendaCacheState = 'fresh' | 'stale' | 'miss'

export interface AgendaSourceEntry {
  rows: Appointment[]
  fetchedAt: number
}

export interface AgendaMonthBucket {
  version: number
  actor: string
  scope: AgendaScope
  zone: string
  month: string
  lastUsedAt: number
  sources: Partial<Record<AgendaSourceName, AgendaSourceEntry>>
}

export interface AgendaBucketKeyParams {
  actor: string
  scope: AgendaScope
  zone: string
  month: string
}

export interface AgendaSourceKeyParams extends AgendaBucketKeyParams {
  source: AgendaSourceName
}

export interface AgendaCacheSnapshot {
  state: AgendaCacheState
  rows: Appointment[]
  fetchedAt?: number
}

interface AgendaIndexEntry {
  id: string
  storageKey: string
  lastUsedAt: number
}

interface AgendaInflightEntry {
  epoch: number
  invalidated: boolean
  background: boolean
  controller: AbortController
  waiters: number
  settled: boolean
  promise: Promise<Appointment[]>
}

export const AGENDA_MAX_MONTHS = 8
export const AGENDA_FRESH_TTL_MS = 30_000
export const AGENDA_STALE_WINDOW_MS = SWR_STALE_WINDOW_MS
export const AGENDA_STORAGE_PREFIX = 'luminovia:agenda-cache:v1:'
export const AGENDA_STORAGE_INDEX_KEY = `${AGENDA_STORAGE_PREFIX}index`

const CACHE_VERSION = 1
const MONTH_PATTERN = /^\d{4}-(0[1-9]|1[0-2])$/
const VALID_SCOPES = new Set<string>(['personal', 'courses'])
const VALID_SOURCES = new Set<string>(['personal', 'assignments', 'courses', 'events'])

const buckets = new Map<string, AgendaMonthBucket>()
const inflight = new Map<string, AgendaInflightEntry>()
const persistedKeys = new Map<string, string>()

let hydrated = false
let cacheEpoch = 0

function makeBucketId(params: AgendaBucketKeyParams): string {
  const { actor, scope, zone, month } = params
  return `${actor.length}:${actor}::${scope}::${zone.length}:${zone}::${month}`
}

function makeSourceInflightKey(params: AgendaSourceKeyParams): string {
  return `${makeBucketId(params)}::${params.source}`
}

function hashKey(input: string): string {
  let h1 = 0x811c9dc5
  let h2 = 0x01000193
  for (let i = 0; i < input.length; i++) {
    const code = input.charCodeAt(i)
    h1 ^= code
    h1 = Math.imul(h1, 0x01000193)
    h2 ^= code + i
    h2 = Math.imul(h2, 0x85ebca6b)
  }
  return `${(h1 >>> 0).toString(16).padStart(8, '0')}${(h2 >>> 0).toString(16).padStart(8, '0')}`
}

function bucketStorageKey(id: string): string {
  return `${AGENDA_STORAGE_PREFIX}b:${hashKey(id)}`
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isAppointmentLike(value: unknown): value is Appointment {
  if (!isPlainObject(value)) return false
  return (
    typeof value.id === 'string' &&
    typeof value.start === 'string' &&
    typeof value.end === 'string' &&
    typeof value.title === 'string' &&
    typeof value.description === 'string'
  )
}

function isValidSourceEntry(value: unknown): value is AgendaSourceEntry {
  if (!isPlainObject(value)) return false
  if (typeof value.fetchedAt !== 'number' || !Number.isFinite(value.fetchedAt)) return false
  if (!Array.isArray(value.rows)) return false
  return value.rows.every(isAppointmentLike)
}

function isValidBucket(value: unknown): value is AgendaMonthBucket {
  if (!isPlainObject(value)) return false
  if (value.version !== CACHE_VERSION) return false
  if (typeof value.actor !== 'string' || !value.actor) return false
  if (typeof value.scope !== 'string' || !VALID_SCOPES.has(value.scope)) return false
  if (typeof value.zone !== 'string' || !value.zone) return false
  if (typeof value.month !== 'string' || !MONTH_PATTERN.test(value.month)) return false
  if (typeof value.lastUsedAt !== 'number' || !Number.isFinite(value.lastUsedAt)) return false
  if (!isPlainObject(value.sources)) return false
  for (const [source, entry] of Object.entries(value.sources)) {
    if (!VALID_SOURCES.has(source)) return false
    if (entry !== undefined && !isValidSourceEntry(entry)) return false
  }
  return true
}

function isValidIndex(value: unknown): value is AgendaIndexEntry[] {
  if (!Array.isArray(value)) return false
  return value.every(
    (entry) =>
      isPlainObject(entry) &&
      typeof entry.id === 'string' &&
      typeof entry.storageKey === 'string' &&
      entry.storageKey.startsWith(`${AGENDA_STORAGE_PREFIX}b:`) &&
      typeof entry.lastUsedAt === 'number' &&
      Number.isFinite(entry.lastUsedAt),
  )
}

function sourceNamesForScope(scope: AgendaScope): readonly AgendaSourceName[] {
  return scope === 'courses' ? ['courses', 'events'] : ['personal', 'assignments']
}

export function agendaSourceNames(scope: AgendaScope): readonly AgendaSourceName[] {
  return sourceNamesForScope(scope)
}

function persistIndex(): void {
  const index: AgendaIndexEntry[] = []
  for (const [id, bucket] of buckets) {
    const storageKey = persistedKeys.get(id)
    if (storageKey) {
      index.push({ id, storageKey, lastUsedAt: bucket.lastUsedAt })
    }
  }
  if (!index.length) {
    removeStorage(AGENDA_STORAGE_INDEX_KEY, 'session')
    return
  }
  writeStorageJson(AGENDA_STORAGE_INDEX_KEY, index, 'session')
}

function removePersistedBucket(id: string): void {
  const storageKey = persistedKeys.get(id)
  if (storageKey) {
    removeStorage(storageKey, 'session')
    persistedKeys.delete(id)
  } else {
    removeStorage(bucketStorageKey(id), 'session')
  }
}

function evictExcessBuckets(limit = AGENDA_MAX_MONTHS): boolean {
  let evicted = false
  while (buckets.size > limit) {
    const oldestId = buckets.keys().next().value
    if (oldestId === undefined) break
    buckets.delete(oldestId)
    removePersistedBucket(oldestId)
    evicted = true
  }
  return evicted
}

function persistBucket(id: string, bucket: AgendaMonthBucket): void {
  const storageKey = bucketStorageKey(id)
  if (writeStorageJson(storageKey, bucket, 'session')) {
    persistedKeys.set(id, storageKey)
    persistIndex()
    return
  }
  // Handle QuotaExceededError by shedding oldest persisted buckets before giving up.
  const candidates = [...persistedKeys.entries()].filter(([existingId]) => existingId !== id)
  for (const [oldestId, oldestKey] of candidates) {
    removeStorage(oldestKey, 'session')
    persistedKeys.delete(oldestId)
    if (writeStorageJson(storageKey, bucket, 'session')) {
      persistedKeys.set(id, storageKey)
      persistIndex()
      return
    }
  }
  persistedKeys.delete(id)
  persistIndex()
}

function ensureHydrated(): void {
  if (hydrated) return
  hydrated = true
  const rawIndex = readStorageJson<unknown>(AGENDA_STORAGE_INDEX_KEY, 'session')
  if (!isValidIndex(rawIndex)) {
    removeStorage(AGENDA_STORAGE_INDEX_KEY, 'session')
    return
  }
  const now = Date.now()
  const maxAge = AGENDA_FRESH_TTL_MS + AGENDA_STALE_WINDOW_MS
  const loaded: Array<{ id: string; storageKey: string; bucket: AgendaMonthBucket }> = []
  let dirty = false
  for (const entry of rawIndex) {
    const rawBucket = readStorageJson<unknown>(entry.storageKey, 'session')
    if (!isValidBucket(rawBucket) || makeBucketId(rawBucket) !== entry.id) {
      removeStorage(entry.storageKey, 'session')
      dirty = true
      continue
    }
    const freshSources: Partial<Record<AgendaSourceName, AgendaSourceEntry>> = {}
    let kept = false
    for (const [name, sourceEntry] of Object.entries(rawBucket.sources) as Array<
      [AgendaSourceName, AgendaSourceEntry | undefined]
    >) {
      if (!sourceEntry) continue
      if (now - sourceEntry.fetchedAt < maxAge) {
        freshSources[name] = sourceEntry
        kept = true
      } else {
        dirty = true
      }
    }
    if (!kept) {
      removeStorage(entry.storageKey, 'session')
      dirty = true
      continue
    }
    loaded.push({
      id: entry.id,
      storageKey: entry.storageKey,
      bucket: { ...rawBucket, sources: freshSources },
    })
  }
  loaded.sort((a, b) => a.bucket.lastUsedAt - b.bucket.lastUsedAt)
  for (const item of loaded) {
    buckets.delete(item.id)
    buckets.set(item.id, item.bucket)
    persistedKeys.set(item.id, item.storageKey)
  }
  if (evictExcessBuckets() || dirty) {
    persistIndex()
  }
}

function touchBucket(id: string, bucket: AgendaMonthBucket, now: number): void {
  bucket.lastUsedAt = now
  buckets.delete(id)
  buckets.set(id, bucket)
  if (persistedKeys.has(id)) {
    persistIndex()
  }
}

export function appointmentIdentity(row: Appointment): string {
  return `${row.job ? 'job:' : ''}${row.id}`
}

/** Keep only rows overlapping [from, to), deduplicated by identity and sorted chronologically. */
export function sliceAppointmentsToRange(rows: readonly Appointment[], from: Date, to: Date): Appointment[] {
  const fromMs = from.getTime()
  const toMs = to.getTime()
  const seen = new Set<string>()
  const out: Appointment[] = []
  for (const row of rows) {
    const startMs = Date.parse(row.start)
    const endMs = Date.parse(row.end)
    if (!Number.isFinite(startMs) || !Number.isFinite(endMs)) continue
    if (startMs >= toMs || endMs <= fromMs) continue
    const key = appointmentIdentity(row)
    if (seen.has(key)) continue
    seen.add(key)
    out.push(row)
  }
  out.sort((a, b) => Date.parse(a.start) - Date.parse(b.start))
  return out
}

export function shiftMonth(month: string, offset: number): string {
  if (!MONTH_PATTERN.test(month)) throw new Error('invalid_month')
  const year = Number(month.slice(0, 4))
  const index = Number(month.slice(5, 7)) - 1 + offset
  const targetYear = year + Math.floor(index / 12)
  const targetMonth = ((index % 12) + 12) % 12
  return `${String(targetYear).padStart(4, '0')}-${String(targetMonth + 1).padStart(2, '0')}`
}

export function adjacentMonths(month: string): [string, string] {
  return [shiftMonth(month, -1), shiftMonth(month, 1)]
}

/** Return sorted unique YYYY-MM keys covering the inclusive local ISO day span [fromDay, toDay]. */
export function monthsForDayRange(fromDay: string, toDay: string): string[] {
  const startMonth = fromDay.slice(0, 7)
  const endMonth = toDay.slice(0, 7)
  if (!MONTH_PATTERN.test(startMonth) || !MONTH_PATTERN.test(endMonth) || startMonth > endMonth) {
    return []
  }
  const result: string[] = []
  let current = startMonth
  for (let i = 0; i < 24; i++) {
    result.push(current)
    if (current === endMonth) break
    current = shiftMonth(current, 1)
  }
  return result
}

export function monthWindowBounds(month: string, zone: string): { start: Date; end: Date } {
  const days = monthDays(month)
  return agendaRange(days[0]!, days.at(-1)!, zone)
}

export function peekAgendaSource(
  params: AgendaSourceKeyParams,
  ttlMs = AGENDA_FRESH_TTL_MS,
  staleWindowMs = AGENDA_STALE_WINDOW_MS,
  touch = true,
): AgendaCacheSnapshot {
  ensureHydrated()
  const id = makeBucketId(params)
  const bucket = buckets.get(id)
  if (!bucket) return { state: 'miss', rows: [] }
  if (
    bucket.actor !== params.actor ||
    bucket.scope !== params.scope ||
    bucket.zone !== params.zone ||
    bucket.month !== params.month
  ) {
    return { state: 'miss', rows: [] }
  }
  const entry = bucket.sources[params.source]
  if (!entry) return { state: 'miss', rows: [] }
  const now = Date.now()
  const age = now - entry.fetchedAt
  if (age >= ttlMs + staleWindowMs) {
    delete bucket.sources[params.source]
    if (!Object.keys(bucket.sources).length) {
      buckets.delete(id)
      removePersistedBucket(id)
      persistIndex()
    } else {
      persistBucket(id, bucket)
    }
    return { state: 'miss', rows: [] }
  }
  if (touch) touchBucket(id, bucket, now)
  return {
    state: age < ttlMs ? 'fresh' : 'stale',
    rows: entry.rows,
    fetchedAt: entry.fetchedAt,
  }
}

export function writeAgendaSource(
  params: AgendaSourceKeyParams,
  rows: readonly Appointment[],
  fetchedAt = Date.now(),
): void {
  ensureHydrated()
  const id = makeBucketId(params)
  const existing = buckets.get(id)
  const nextBucket: AgendaMonthBucket = existing
    ? {
        ...existing,
        lastUsedAt: fetchedAt,
        sources: {
          ...existing.sources,
          [params.source]: { rows: [...rows], fetchedAt },
        },
      }
    : {
        version: CACHE_VERSION,
        actor: params.actor,
        scope: params.scope,
        zone: params.zone,
        month: params.month,
        lastUsedAt: fetchedAt,
        sources: {
          [params.source]: { rows: [...rows], fetchedAt },
        },
      }
  buckets.delete(id)
  buckets.set(id, nextBucket)
  evictExcessBuckets()
  persistBucket(id, nextBucket)
}

export function evictAgendaSource(params: AgendaSourceKeyParams): void {
  ensureHydrated()
  const id = makeBucketId(params)
  const bucket = buckets.get(id)
  if (!bucket || !bucket.sources[params.source]) return
  delete bucket.sources[params.source]
  if (!Object.keys(bucket.sources).length) {
    buckets.delete(id)
    removePersistedBucket(id)
    persistIndex()
  } else {
    persistBucket(id, bucket)
  }
}

function abortReason(signal: AbortSignal): unknown {
  return signal.reason ?? new DOMException('Aborted', 'AbortError')
}

function attachWaiter(
  key: string,
  record: AgendaInflightEntry,
  callerSignal?: AbortSignal,
): Promise<Appointment[]> {
  record.waiters++
  if (!callerSignal) {
    let released = false
    return record.promise.finally(() => {
      if (released) return
      released = true
      record.waiters--
    })
  }
  return new Promise<Appointment[]>((resolve, reject) => {
    let done = false
    const detach = () => {
      callerSignal.removeEventListener('abort', onAbort)
    }
    const onAbort = () => {
      if (done) return
      done = true
      detach()
      record.waiters--
      if (record.waiters === 0 && !record.settled && !record.background) {
        if (inflight.get(key) === record) inflight.delete(key)
        record.invalidated = true
        record.controller.abort(abortReason(callerSignal))
      }
      reject(abortReason(callerSignal))
    }
    callerSignal.addEventListener('abort', onAbort, { once: true })
    record.promise.then(
      (rows) => {
        if (done) return
        done = true
        detach()
        record.waiters--
        resolve(rows)
      },
      (err) => {
        if (done) return
        done = true
        detach()
        record.waiters--
        reject(err)
      },
    )
  })
}

export interface LoadAgendaSourceOptions extends AgendaSourceKeyParams {
  loader: (signal: AbortSignal) => Promise<Appointment[]>
  ttlMs?: number
  staleWindowMs?: number
  force?: boolean
  background?: boolean
  signal?: AbortSignal
}

/**
 * Deduplicate and cache a single month/source read in L1 memory + L2 sessionStorage.
 * If `force` is false and the bucket entry is fresh, returns immediately without calling `loader`.
 */
export function loadAgendaSource(options: LoadAgendaSourceOptions): Promise<Appointment[]> {
  if (options.signal?.aborted) {
    return Promise.reject(abortReason(options.signal))
  }
  const ttlMs = options.ttlMs ?? AGENDA_FRESH_TTL_MS
  const staleWindowMs = options.staleWindowMs ?? AGENDA_STALE_WINDOW_MS
  const params: AgendaSourceKeyParams = {
    actor: options.actor,
    scope: options.scope,
    zone: options.zone,
    month: options.month,
    source: options.source,
  }

  if (!options.force) {
    const cached = peekAgendaSource(params, ttlMs, staleWindowMs)
    if (cached.state === 'fresh') {
      return Promise.resolve(cached.rows)
    }
  }

  const key = makeSourceInflightKey(params)
  const existing = inflight.get(key)
  if (existing && existing.epoch === cacheEpoch && !options.force) {
    return attachWaiter(key, existing, options.signal)
  }
  if (existing) {
    existing.invalidated = true
    inflight.delete(key)
  }

  const controller = new AbortController()
  const record: AgendaInflightEntry = {
    epoch: cacheEpoch,
    invalidated: false,
    background: Boolean(options.background),
    controller,
    waiters: 0,
    settled: false,
    promise: Promise.resolve([]),
  }
  inflight.set(key, record)

  let raw: Promise<Appointment[]>
  try {
    raw = Promise.resolve(options.loader(controller.signal))
  } catch (error) {
    raw = Promise.reject(error)
  }

  record.promise = raw
    .then((rows) => {
      if (!record.invalidated && record.epoch === cacheEpoch && ttlMs > 0) {
        const bounds = monthWindowBounds(params.month, params.zone)
        const scoped = sliceAppointmentsToRange(rows, bounds.start, bounds.end)
        writeAgendaSource(params, scoped)
        return scoped
      }
      return rows
    })
    .catch((error) => {
      if (!record.invalidated && record.epoch === cacheEpoch && accessDenied(error)) {
        evictAgendaSource(params)
      }
      throw error
    })
    .finally(() => {
      record.settled = true
      if (inflight.get(key) === record) inflight.delete(key)
    })

  return attachWaiter(key, record, options.signal)
}

function clearPersistedIndexAndKeys(): void {
  const rawIndex = readStorageJson<unknown>(AGENDA_STORAGE_INDEX_KEY, 'session')
  if (isValidIndex(rawIndex)) {
    for (const entry of rawIndex) {
      removeStorage(entry.storageKey, 'session')
    }
  }
  for (const storageKey of persistedKeys.values()) {
    removeStorage(storageKey, 'session')
  }
  persistedKeys.clear()
  removeStorage(AGENDA_STORAGE_INDEX_KEY, 'session')
}

export function clearAgendaCache(): void {
  cacheEpoch++
  buckets.clear()
  clearPersistedIndexAndKeys()
  hydrated = true
  const active = [...inflight.values()]
  inflight.clear()
  for (const record of active) {
    record.invalidated = true
    record.controller.abort(new DOMException('Agenda cache cleared', 'AbortError'))
  }
}

export function invalidateAgendaCache(actor?: string): void {
  if (!actor) {
    clearAgendaCache()
    return
  }
  cacheEpoch++
  for (const [id, bucket] of buckets) {
    if (bucket.actor === actor) {
      buckets.delete(id)
      removePersistedBucket(id)
    }
  }
  persistIndex()
  const prefix = `${actor.length}:${actor}::`
  for (const [key, record] of inflight) {
    if (key.startsWith(prefix)) {
      record.invalidated = true
      inflight.delete(key)
      record.controller.abort(new DOMException('Agenda cache invalidated', 'AbortError'))
    }
  }
}

export function agendaCacheStats(): { months: number; persisted: number; inflight: number } {
  ensureHydrated()
  return {
    months: buckets.size,
    persisted: persistedKeys.size,
    inflight: inflight.size,
  }
}

function shouldInvalidatePrefixes(prefixes: readonly string[]): boolean {
  return prefixes.some((prefix) => {
    const normalized = prefix.trim().toLowerCase()
    return (
      !normalized ||
      normalized === 'agenda' ||
      normalized.startsWith('agenda:') ||
      normalized.startsWith('agenda-') ||
      normalized === 'calendar' ||
      normalized.startsWith('calendar:')
    )
  })
}

onClearQueryCache(() => {
  clearAgendaCache()
})

onInvalidateDomainCache((prefixes) => {
  if (shouldInvalidatePrefixes(prefixes)) {
    clearAgendaCache()
  }
})
