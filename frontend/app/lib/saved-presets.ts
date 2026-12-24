/** Lightweight per-user localStorage filter preset store (max 10 presets per scope). */

export interface FilterPreset<T> {
  id: string
  name: string
  filters: T
  createdAt: string
}

const MAX_PRESETS = 10
const STORAGE_PREFIX = 'luminovia:presets:v1:'

function storageKey(scope: string, userId: string): string {
  return `${STORAGE_PREFIX}${encodeURIComponent(scope)}:${encodeURIComponent(userId)}`
}

function isStorageAvailable(): boolean {
  try {
    return typeof window !== 'undefined' && typeof window.localStorage !== 'undefined'
  } catch {
    return false
  }
}

export function loadFilterPresets<T>(scope: string, userId: string): FilterPreset<T>[] {
  if (!scope || !userId || !isStorageAvailable()) return []
  try {
    const raw = window.localStorage.getItem(storageKey(scope, userId))
    if (!raw) return []
    const parsed = JSON.parse(raw) as unknown
    if (!Array.isArray(parsed)) return []
    return parsed
      .filter(
        (item): item is FilterPreset<T> =>
          typeof item === 'object' &&
          item !== null &&
          typeof (item as FilterPreset<T>).id === 'string' &&
          typeof (item as FilterPreset<T>).name === 'string' &&
          'filters' in item &&
          typeof (item as FilterPreset<T>).createdAt === 'string',
      )
      .slice(0, MAX_PRESETS)
  } catch {
    return []
  }
}

function writePresets<T>(scope: string, userId: string, presets: FilterPreset<T>[]): void {
  if (!scope || !userId || !isStorageAvailable()) return
  try {
    window.localStorage.setItem(storageKey(scope, userId), JSON.stringify(presets.slice(0, MAX_PRESETS)))
  } catch {
    // Ignore storage quota or privacy-mode errors so filtering keeps working.
  }
}

export function saveFilterPreset<T>(
  scope: string,
  userId: string,
  name: string,
  filters: T,
): FilterPreset<T>[] {
  const trimmed = name.trim().slice(0, 80)
  if (!trimmed || !scope || !userId) return loadFilterPresets<T>(scope, userId)
  const existing = loadFilterPresets<T>(scope, userId)
  const preset: FilterPreset<T> = {
    id: `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`,
    name: trimmed,
    filters,
    createdAt: new Date().toISOString(),
  }
  const next = [
    preset,
    ...existing.filter((item) => item.name.toLowerCase() !== trimmed.toLowerCase()),
  ].slice(0, MAX_PRESETS)
  writePresets(scope, userId, next)
  return next
}

export function deleteFilterPreset<T>(scope: string, userId: string, id: string): FilterPreset<T>[] {
  if (!scope || !userId) return []
  const next = loadFilterPresets<T>(scope, userId).filter((item) => item.id !== id)
  writePresets(scope, userId, next)
  return next
}
