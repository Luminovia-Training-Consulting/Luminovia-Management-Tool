/** Best-effort browser storage helpers that fail quietly under restricted/private browsing. */

export type StorageKind = 'local' | 'session'

function getStore(kind: StorageKind): Storage | null {
  if (typeof window === 'undefined') return null
  try {
    return kind === 'session' ? window.sessionStorage : window.localStorage
  } catch {
    return null
  }
}

export function readStorage(key: string, kind: StorageKind = 'local'): string | null {
  const store = getStore(kind)
  if (!store) return null
  try {
    return store.getItem(key)
  } catch {
    return null
  }
}

export function writeStorage(key: string, value: string, kind: StorageKind = 'local'): boolean {
  const store = getStore(kind)
  if (!store) return false
  try {
    store.setItem(key, value)
    return true
  } catch {
    return false
  }
}

export function removeStorage(key: string, kind: StorageKind = 'local'): boolean {
  const store = getStore(kind)
  if (!store) return false
  try {
    store.removeItem(key)
    return true
  } catch {
    return false
  }
}

export function readStorageJson<T>(key: string, kind: StorageKind = 'local'): T | null {
  const raw = readStorage(key, kind)
  if (raw === null) return null
  try {
    return JSON.parse(raw) as T
  } catch {
    return null
  }
}

export function writeStorageJson(key: string, value: unknown, kind: StorageKind = 'local'): boolean {
  try {
    return writeStorage(key, JSON.stringify(value), kind)
  } catch {
    return false
  }
}
